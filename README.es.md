[English](README.md) · **Español**

# Wakerd

Duerme hasta que te toca. App de bandeja para Windows que solo muestra lo que te bloquea en GitHub y GitLab.

<p>
  <img src="docs/card-light.png" alt="Tarjeta de cristal con 4 cosas pendientes, tema claro" width="340">
  <img src="docs/card-dark.png" alt="La misma tarjeta en tema oscuro" width="340">
</p>
<p>
  <img src="docs/list-light.png" alt="Lista completa, tema claro" width="340">
  <img src="docs/list-dark.png" alt="Lista completa, tema oscuro" width="340">
</p>

**Estado: primera versión.** Probada en Windows 11 con GitHub. GitLab tiene pruebas automáticas, pero aún no se ha usado con un servidor real.

## Instalación

1. Descarga `wakerd-windows-x64.zip` de [la última versión](../../releases/latest).
2. Descomprímelo en una carpeta fija, por ejemplo `%LOCALAPPDATA%\Programs\Wakerd`, y abre `wakerd.exe`.

El programa no está firmado, así que Windows puede mostrar «Windows protegió su PC». Puedes comprobar que el archivo salió de este repositorio con [GitHub CLI](https://cli.github.com):

```
gh attestation verify wakerd-windows-x64.zip --repo GabinoTechOs/wakerd
```

Si te convence, pulsa «Más información» → «Ejecutar de todas formas». Para probarla sin cuentas, ábrela con `--demo`.

Para quitarla: apaga «Iniciar con Windows», quita tus cuentas en Ajustes, sal desde el icono y borra su carpeta y `%APPDATA%\wakerd`.

## Qué hace

- Muestra cuatro cosas: revisiones que te piden, cambios que te han pedido, CI fallido en tus PR y PR listos para fusionar.
- Pospone hasta que acabe el CI, haya novedades, pase una hora o sea mañana a las 9:00.
- Tarjeta fija en el escritorio con lo primero que te espera y un contador por tipo. Se arrastra, recuerda su sitio y puede quedarse siempre encima. Es de cristal: refleja tu fondo de pantalla, sin capturar la pantalla, y hace ondas al tocarla.
- Avisos nativos, «No molestar» por horario y repos silenciados.
- Varias cuentas de GitHub, GitLab.com y GitLab propio.
- Español, inglés, italiano, portugués, francés y alemán.

| Tecla | Acción |
|---|---|
| `Ctrl+Alt+W` | Mostrar u ocultar |
| `↑` `↓` `Intro` | Moverse y abrir |
| `S` / `C` / `R` | Posponer / copiar checkout / actualizar |
| `Esc` | Volver u ocultar |

Opciones: `--demo`, `--background`, `--dark`, `--lang=it`.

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
