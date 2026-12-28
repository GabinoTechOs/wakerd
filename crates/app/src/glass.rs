//! Cristal de la tarjeta: el fondo de pantalla desenfocado, curvado en los
//! bordes como una lente y deformado por las ondas. Solo calcula píxeles; no
//! captura la pantalla, así que no ve las ventanas que haya detrás.
use slint::{Rgba8Pixel, SharedPixelBuffer};

/// El fondo se guarda reducido: después del desenfoque no se nota.
const SHRINK: usize = 4;
/// Radio de las esquinas, en píxeles lógicos.
const RADIUS: f32 = 22.0;
/// Ancho del borde que curva la luz.
const BEVEL: f32 = 16.0;
/// Segundos que tarda una onda en apagarse.
pub const RIPPLE: f32 = 1.1;

type Rgb = [f32; 3];

pub struct Backdrop {
    w: usize,
    h: usize,
    px: Vec<Rgb>,
}

impl Backdrop {
    pub fn plain(c: Rgb) -> Self {
        Self { w: 1, h: 1, px: vec![c] }
    }

    /// Recorta la imagen para llenar el monitor, como el ajuste «Rellenar» de
    /// Windows, la reduce y la desenfoca.
    pub fn new(img: &SharedPixelBuffer<Rgba8Pixel>, monitor: (u32, u32)) -> Option<Self> {
        let (iw, ih) = (img.width() as usize, img.height() as usize);
        let (w, h) = (monitor.0 as usize / SHRINK, monitor.1 as usize / SHRINK);
        if iw == 0 || ih == 0 || w == 0 || h == 0 {
            return None;
        }
        let src = img.as_slice();
        let k = (iw as f32 / w as f32).min(ih as f32 / h as f32);
        let (ox, oy) = ((iw as f32 - w as f32 * k) / 2.0, (ih as f32 - h as f32 * k) / 2.0);
        let at = |v: f32, max: usize| (v.max(0.0) as usize).min(max - 1);
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                // Cuatro muestras por celda bastan: lo siguiente es desenfocar.
                let mut c = [0.0; 3];
                for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let p = src[at(oy + (y as f32 + dy) * k, ih) * iw + at(ox + (x as f32 + dx) * k, iw)];
                    for (c, v) in c.iter_mut().zip([p.r, p.g, p.b]) {
                        *c += f32::from(v) / (4.0 * 255.0);
                    }
                }
                px.push(c);
            }
        }
        // Dos pasadas de caja se parecen bastante a un desenfoque gaussiano.
        for _ in 0..2 {
            px = blur_rows(&px, w, h);
            px = blur_rows(&px, h, w);
        }
        Some(Self { w, h, px })
    }

    /// Color interpolado, en píxeles físicos del monitor.
    fn sample(&self, x: f32, y: f32) -> Rgb {
        let fx = (x / SHRINK as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
        let fy = (y / SHRINK as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (fx.fract(), fy.fract());
        let p = |x, y| self.px[y * self.w + x];
        let (a, b, c, d) = (p(x0, y0), p(x1, y0), p(x0, y1), p(x1, y1));
        std::array::from_fn(|i| {
            let (top, bottom) = (a[i] + (b[i] - a[i]) * tx, c[i] + (d[i] - c[i]) * tx);
            top + (bottom - top) * ty
        })
    }
}

/// Desenfoca cada fila y devuelve la imagen traspuesta: dos llamadas la dejan
/// desenfocada en ambos ejes y en su orientación.
fn blur_rows(px: &[Rgb], w: usize, h: usize) -> Vec<Rgb> {
    const R: usize = 3;
    let mut out = vec![[0.0; 3]; px.len()];
    for y in 0..h {
        let row = &px[y * w..(y + 1) * w];
        for x in 0..w {
            let mut c = [0.0; 3];
            for i in 0..=2 * R {
                let p = row[(x + i).saturating_sub(R).min(w - 1)];
                for (c, v) in c.iter_mut().zip(p) {
                    *c += v / (2 * R + 1) as f32;
                }
            }
            out[x * h + y] = c;
        }
    }
    out
}

fn luma(c: Rgb) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

/// Cuánto velo hace falta para que el texto se lea sobre un fondo con esa luz.
fn veil(light: f32, dark: bool) -> (f32, f32) {
    let (target, ink) = if dark { (0.17, 0.05) } else { (0.88, 1.0) };
    let need = if (light - ink).abs() < 0.01 { 0.0 } else { (light - target) / (light - ink) };
    (ink, need.clamp(0.35, 0.92))
}

/// Onda activa: centro en píxeles lógicos y segundos desde el toque.
#[derive(Clone, Copy)]
pub struct Ripple {
    pub x: f32,
    pub y: f32,
    pub age: f32,
}

pub struct Pane {
    /// Esquina de la tarjeta dentro de su monitor, en píxeles físicos.
    pub origin: (i32, i32),
    /// Tamaño físico.
    pub size: (u32, u32),
    pub scale: f32,
    pub dark: bool,
}

pub fn render(back: &Backdrop, pane: &Pane, ripples: &[Ripple]) -> SharedPixelBuffer<Rgba8Pixel> {
    let (w, h) = pane.size;
    let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    let (fw, fh, s) = (w as f32, h as f32, pane.scale);
    let (ox, oy) = (pane.origin.0 as f32, pane.origin.1 as f32);
    let r = (RADIUS * s).min(fh / 2.0).min(fw / 2.0);

    let mut light = 0.0;
    for j in 0..6 {
        for i in 0..10 {
            light += luma(back.sample(ox + fw * (i as f32 + 0.5) / 10.0, oy + fh * (j as f32 + 0.5) / 6.0)) / 60.0;
        }
    }
    let (ink, veil) = veil(light, pane.dark);

    for (i, p) in out.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((i % w as usize) as f32 + 0.5, (i / w as usize) as f32 + 0.5);
        // Distancia al borde del rectángulo redondeado (negativa dentro) y su normal.
        let (cx, cy) = (x - fw / 2.0, y - fh / 2.0);
        let (qx, qy) = (cx.abs() - fw / 2.0 + r, cy.abs() - fh / 2.0 + r);
        let corner = qx.max(0.0).hypot(qy.max(0.0));
        let dist = corner + qx.max(qy).min(0.0) - r;
        let alpha = (0.5 - dist).clamp(0.0, 1.0);
        if alpha == 0.0 {
            continue;
        }
        let (nx, ny) = if corner > 0.0 {
            (qx.max(0.0) / corner * cx.signum(), qy.max(0.0) / corner * cy.signum())
        } else if qx > qy {
            (cx.signum(), 0.0)
        } else {
            (0.0, cy.signum())
        };

        // Lente: cerca del borde se ve lo que hay más allá, comprimido.
        let edge = (1.0 + dist / (BEVEL * s)).clamp(0.0, 1.0);
        let bend = edge * edge * 34.0 * s;
        let (mut dx, mut dy) = (nx * bend, ny * bend);

        // Agua: un anillo que se abre desde el toque y pierde fuerza.
        let mut shine = 0.0;
        for q in ripples {
            let (rx, ry) = (x - q.x * s, y - q.y * s);
            let d = rx.hypot(ry).max(0.001);
            let t = (q.age / RIPPLE).clamp(0.0, 1.0);
            let u = (d - (6.0 + 330.0 * q.age) * s) / (26.0 * s);
            let wave = (-u * u).exp() * (u * 4.2).cos() * (1.0 - t) * (1.0 - t);
            dx += rx / d * wave * 22.0 * s;
            dy += ry / d * wave * 22.0 * s;
            // La luz viene de arriba a la izquierda: una cara brilla y la otra no.
            shine += wave * (0.16 - 0.10 * (rx + ry) / d);
        }

        let c = back.sample(ox + x + dx, oy + y + dy);
        // Canto: brillo fino hacia la luz y en la esquina opuesta.
        let facing = (nx * 0.55 + ny * 0.83).abs();
        let rim = (1.0 - (-dist - 0.8 * s).abs() / (1.3 * s)).clamp(0.0, 1.0) * (0.25 + 0.65 * facing * facing);
        let glow = edge * edge * if pane.dark { 0.05 } else { 0.10 };
        // En el borde el velo afloja: ahí no hay texto y se aprecia la lente.
        let v = veil * (1.0 - 0.45 * edge * edge);
        let rgb: [u8; 3] = std::array::from_fn(|i| {
            // Algo más de color, como el cristal de verdad.
            let vivid = luma(c) + (c[i] - luma(c)) * 1.35;
            let base = vivid + (ink - vivid) * v + glow + shine;
            let lit = base + (1.0 - base) * rim * if pane.dark { 0.55 } else { 0.9 };
            (lit.clamp(0.0, 1.0) * alpha * 255.0 + 0.5) as u8
        });
        *p = Rgba8Pixel { r: rgb[0], g: rgb[1], b: rgb[2], a: (alpha * 255.0 + 0.5) as u8 };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(dark: bool) -> Pane {
        Pane { origin: (100, 50), size: (300, 174), scale: 1.0, dark }
    }

    fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
        let lum = |c: [u8; 3]| {
            let l = c.map(|v| {
                let v = f32::from(v) / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            });
            0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2] + 0.05
        };
        let (a, b) = (lum(a), lum(b));
        a.max(b) / a.min(b)
    }

    /// Las tintas son las de `Ink` en `card.slint`.
    #[test]
    fn el_texto_se_lee_sobre_cualquier_fondo() {
        let light = [[0x1b, 0x1d, 0x21], [0x45, 0x4a, 0x53], [0x70, 0x45, 0x00], [0x9c, 0x1c, 0x15], [0x12, 0x57, 0x2d]];
        let dark = [[0xf4, 0xf5, 0xf8], [0xc3, 0xc8, 0xd2], [0xf7, 0xc7, 0x6a], [0xff, 0xa3, 0x9b], [0x93, 0xe0, 0xb1]];
        let walls = [[0.0; 3], [1.0; 3], [0.5; 3], [0.75, 0.3, 0.2], [0.1, 0.3, 0.8], [0.9, 0.9, 0.1]];
        for (is_dark, inks) in [(false, light), (true, dark)] {
            for wall in walls {
                let img = render(&Backdrop::plain(wall), &pane(is_dark), &[]);
                let p = img.as_slice()[60 * 300 + 150];
                for ink in inks {
                    let c = contrast(ink, [p.r, p.g, p.b]);
                    assert!(c >= 4.5, "oscuro={is_dark} fondo={wall:?} tinta={ink:?}: {c:.2}");
                }
            }
        }
    }

    #[test]
    fn esquinas_transparentes_y_centro_opaco() {
        let img = render(&Backdrop::plain([0.5; 3]), &pane(false), &[]);
        let a = |x: usize, y: usize| img.as_slice()[y * 300 + x].a;
        assert_eq!([a(0, 0), a(299, 0), a(0, 173), a(299, 173)], [0; 4]);
        assert_eq!([a(150, 87), a(150, 0), a(0, 87)], [255; 3]);
    }

    #[test]
    fn la_onda_deforma_y_se_apaga() {
        let b = Backdrop::plain([0.5; 3]);
        let still = render(&b, &pane(false), &[]);
        let at = |age| render(&b, &pane(false), &[Ripple { x: 150.0, y: 87.0, age }]);
        assert_ne!(at(0.2).as_slice(), still.as_slice());
        assert_eq!(at(RIPPLE).as_slice(), still.as_slice());
    }

    #[test]
    fn rellena_el_monitor_sin_deformar() {
        // Mitad izquierda negra y derecha blanca, más ancha que el monitor.
        let mut img = SharedPixelBuffer::<Rgba8Pixel>::new(400, 100);
        for (i, p) in img.make_mut_slice().iter_mut().enumerate() {
            let v = if i % 400 < 200 { 0 } else { 255 };
            *p = Rgba8Pixel { r: v, g: v, b: v, a: 255 };
        }
        let b = Backdrop::new(&img, (400, 400)).unwrap();
        assert!(b.sample(20.0, 200.0)[0] < 0.05);
        assert!(b.sample(380.0, 200.0)[0] > 0.95);
        assert!(Backdrop::new(&img, (0, 0)).is_none());
    }
}
