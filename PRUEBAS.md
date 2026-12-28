# Prueba en Windows (unos 15 minutos)

Compila con `cargo build --release` y abre PowerShell en `target\release`.

## 1. Sin cuentas: `.\wakerd.exe --demo`

- [ ] La ventana sale junto a la bandeja y no aparece en la barra de tareas.
- [ ] Clic en el icono: oculta y muestra. Clic fuera: se oculta.
- [ ] Clic derecho en el icono: Abrir, Ajustes y Salir.
- [ ] `Ctrl+Alt+W` muestra y oculta.
- [ ] En el primer elemento: Posponer → **Cuando acabe el CI**. A los 10 segundos vuelve y salta un aviso de Windows.
- [ ] Copiar checkout pega `gh pr checkout 482`.
- [ ] Ajustes → Idioma cambia todo al momento.
- [ ] La tarjeta sale arriba a la derecha. Se arrastra sin que se abra la lista al soltar.
- [ ] Clic en la tarjeta: lista completa. Clic en un contador: solo ese tipo, y «Ver todo» lo quita.
- [ ] La chincheta la deja encima de las demás ventanas; sin ella, las demás la tapan.
- [ ] El cristal cambia al arrastrarla y al tocarla sale una onda.
- [ ] Al posponerlo todo, la tarjeta se encoge.
- [ ] Ajustes → Mostrar la tarjeta en el escritorio la quita y la devuelve.

**CPU y RAM (lo más importante).** Con la demo abierta, y luego con la ventana oculta:

```powershell
powershell -ExecutionPolicy Bypass -File ..\..\scripts\medir.ps1
```

`CpuPct1Core` debe quedar cerca de 0 en los dos casos. En Windows 11 da 0.

## 2. Con tu cuenta: `.\wakerd.exe`

Sal antes de la demo desde el icono.

- [ ] Añadir cuenta → Abrir la página: GitHub sale con Pull requests, Commit statuses y Actions en solo lectura.
- [ ] Pegar el token: se guarda y aparecen tus PR.
- [ ] En un repo **privado** con Actions se ve el estado del CI.
- [ ] Pospón algo, sal y vuelve a abrir: sigue pospuesto.
- [ ] Mueve la tarjeta, sal y vuelve a abrir: sale en el mismo sitio.
- [ ] Iniciar con Windows: funciona tras reiniciar.

Si algo falla, `.\wakerd-probe.exe check` da el detalle de cada cuenta. No muestra el token, pero sí títulos y nombres de repos: revísalo antes de compartirlo.
