[English](README.md) · **Español**

# Wakerd

![Wakerd. Duerme hasta que te toca. Una tarjeta de cristal en el escritorio dice que 4 cosas te esperan.](docs/cover-es.png)

![La tarjeta de cristal aparece en el escritorio y abre la lista de pull requests y merge requests que te esperan.](docs/media/wakerd-demo.gif)

[![CI](https://github.com/GabinoTechOs/wakerd/actions/workflows/ci.yml/badge.svg)](https://github.com/GabinoTechOs/wakerd/actions/workflows/ci.yml)

Wakerd es una app pequeña para Windows que muestra los pull requests que te esperan **a ti** en GitHub y GitLab, y nada más.

## El problema

GitHub y GitLab te avisan de todo: comentarios, menciones, bots, compilaciones que salieron bien. La revisión que alguien de tu equipo espera desde ayer se ve igual que el resto, así que se pierde. Acabas abriendo la web varias veces al día solo para preguntarte «¿alguien me está esperando?».

![A la izquierda, una columna larga de avisos. A la derecha, la lista de Wakerd con solo los 4 que te necesitan.](docs/problem-es.png)

Wakerd responde a esa pregunta desde tu escritorio. Solo muestra cuatro cosas:

| | Qué significa |
|---|---|
| **Esperan tu revisión** | Alguien no puede seguir hasta que mires su PR |
| **Te han pedido cambios** | Ya revisaron tu PR y el siguiente paso es tuyo |
| **El CI ha fallado** | Tu PR está roto |
| **Listo para fusionar** | Tu PR está aprobado y solo falta el botón |

Cuando nada te espera, la tarjeta se encoge a una línea y te lo dice.

## Cómo se ve

**Una tarjeta de cristal en tu escritorio.** Muestra lo primero que te espera y un contador por tipo. Dobla la luz de tu fondo de pantalla y hace ondas como el agua cuando la tocas. Arrástrala a donde quieras o fíjala encima de todo.

<p>
  <img src="docs/ripple.webp" alt="La tarjeta clara: una onda de agua cruza el cristal al tocarla" width="400">
  <img src="docs/card-dark.png" alt="La misma tarjeta en tema oscuro" width="400">
</p>

**La lista completa, a un clic.** Abre el PR, copia el comando de checkout o posponlo hasta que termine el CI, haya actividad nueva, pase una hora o sean las 9:00 de mañana.

<p>
  <img src="docs/list-light-es.png" alt="Lista completa, tema claro" width="400">
  <img src="docs/list-dark-es.png" alt="Lista completa, tema oscuro" width="400">
</p>

Además tiene:

- Avisos nativos, con no molestar por horario y repos silenciados.
- Varias cuentas a la vez: GitHub, GitLab.com y GitLab propio.
- Español, inglés, italiano, portugués, francés y alemán.
- Sin telemetría ni servidor propio. Tu token se queda en el Administrador de credenciales de Windows.

**Estado: primera versión.** Probada en Windows 11 con GitHub. GitLab se contrastó con la API real de gitlab.com sin token (proyectos públicos, formas GraphQL, paginación, 401/404). Las rutas autenticadas siguen necesitando un token `read_api`; ver `cargo run -p wakerd-core --example gitlab_probe`.

## Instalación

1. Descarga `wakerd-windows-x64.zip` de [Releases](../../releases). Si aún no hay ninguna, [compílala tú](#desarrollo).
2. Descomprímelo en una carpeta fija, por ejemplo `%LOCALAPPDATA%\Programs\Wakerd`, y abre `wakerd.exe`.

El programa no está firmado, así que Windows puede mostrar «Windows protegió su PC». Las opciones y precios están en [docs/smartscreen.md](docs/smartscreen.md). Puedes comprobar que el archivo salió de este repositorio con [GitHub CLI](https://cli.github.com):

```
gh attestation verify wakerd-windows-x64.zip --repo GabinoTechOs/wakerd
```

Si te convence, pulsa «Más información» → «Ejecutar de todas formas». Para probarla sin cuentas, ábrela con `--demo` o define `WAKERD_DEMO=1`.

Para quitarla: apaga «Iniciar con Windows», quita tus cuentas en Ajustes, sal desde el icono y borra su carpeta y `%APPDATA%\wakerd`.

## Atajos

| Tecla | Acción |
|---|---|
| `Ctrl+Alt+W` | Mostrar u ocultar |
| `↑` `↓` `Intro` | Moverse y abrir |
| `S` / `C` / `R` | Posponer / copiar checkout / actualizar |
| `Esc` | Volver u ocultar |

Opciones: `--demo` (o `WAKERD_DEMO=1`), `--background`, `--dark`, `--lang=it`.

## Permisos

| Plataforma | Token | Permisos |
|---|---|---|
| GitHub | fine-grained | Pull requests, Commit statuses y Actions: *Read-only* |
| GitLab | personal | `read_api` |

Un token fine-grained cubre un solo propietario. Añade una cuenta por cada organización. Como esos tokens no llegan a la API de Checks, en repos privados el estado del CI se lee de Actions; otros proveedores de CI que solo publiquen Checks no se verán.

## Seguridad

- Los tokens viven en el Administrador de credenciales, nunca en archivos.
- `%APPDATA%\wakerd` guarda ajustes, cuentas y estado. Contiene URL de PR, con el nombre del repo, pero no títulos ni autores.
- Solo HTTPS, con los certificados del sistema. No se siguen redirecciones: el token no sale de su host.
- Los enlaces solo se abren si pertenecen a una cuenta configurada.
- Los títulos se limpian de caracteres de control y de dirección de texto.
- Sin telemetría ni servidor propio.

## Desarrollo

Necesitas [Rust](https://rustup.rs) y las herramientas de C++ de Visual Studio.

```
cargo test --workspace
cargo build --release
```

- `crates/core`: adaptadores, estados, sondeo y red. Sin interfaz.
- `crates/app`: `wakerd` (bandeja) y `wakerd-probe` (diagnóstico, solo en español).

Para añadir un idioma, copia un bloque en `crates/core/src/i18n.rs`. Si falta un texto, no compila.

Para colaborar, lee [CONTRIBUTING.md](CONTRIBUTING.md). Los fallos de seguridad, por favor, [en privado](SECURITY.md).

## Licencia

[MIT](LICENSE). Interfaz hecha con [Slint](https://slint.dev), bajo su licencia Royalty-free. La descarga incluye los avisos de las demás librerías en `THIRD-PARTY-LICENSES.txt`.
