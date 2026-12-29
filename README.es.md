<p align="center">
  <img src="docs/brand/openglance.svg" width="100" height="100" alt="OpenGlance">
</p>

<h1 align="center">OpenGlance</h1>

<p align="center"><strong>Transcripción en directo y respuestas para tus reuniones en Mac</strong></p>

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · **Español**

OpenGlance da prioridad al procesamiento local. La ventana flotante muestra la transcripción arriba y las respuestas de la IA abajo. Después de la llamada, puedes reunir las decisiones de varias reuniones en un resumen para la próxima sesión. No necesitas una cuenta de OpenGlance.

[Guía de uso](docs/guide.md) · [Series de reuniones](docs/meeting-series.md) · [Versiones](https://github.com/andrewdeng318/OpenGlance/releases) · [Contribuir](CONTRIBUTING.md)

### Pruébalo en una reunión semanal

- **Durante la reunión**, pregunta «¿Qué cambió en el alcance del lanzamiento?». Puedes seguir leyendo la transcripción mientras llega la respuesta.
- **Después**, comprueba las citas de las notas y escribe `/actions` para revisar los compromisos.
- **Antes de la próxima reunión**, elige la serie del proyecto, revisa el resumen y escribe `/agenda riesgos del lanzamiento` para preparar el orden del día. Tú eliges qué información reutilizar.

## Ejecutar desde el código fuente

Necesitas macOS 13 o posterior, las herramientas de línea de comandos de Xcode, Rust 1.94 o posterior, Node.js 24 y pnpm 11.0.3. La aplicación está en desarrollo. Los modelos de voz y de chat se configuran por separado.

```sh
git clone https://github.com/andrewdeng318/OpenGlance.git
cd OpenGlance
pnpm install --frozen-lockfile
pnpm tauri dev
```

## Tu primera reunión

1. Abre **Models & Audio**. Para trabajar en local, inicia servicios de voz y chat compatibles con la API de OpenAI, introduce sus direcciones de bucle local y los identificadores de los modelos, y prueba las conexiones.
2. En **New meeting**, elige una plantilla y comprueba las entradas de audio. Concede los permisos necesarios para el micrófono o el audio del sistema. Empieza cuando todos estén de acuerdo.
3. Pulsa **Save & End** para abrir la transcripción guardada. Revisa las notas antes de usarlas en otra reunión.

> El modo local usa conexiones de bucle local. Comprueba si el servicio reenvía las solicitudes. Los modos en la nube e híbrido pueden enviar el contenido seleccionado al proveedor que configures. Los registros se guardan en el equipo y se pueden exportar a JSON y Markdown. Comprueba qué se ve antes de compartir la pantalla.

---

Desarrollado con Tauri 2 y Rust. Consulta la [arquitectura](docs/architecture.md), las [pruebas](docs/guide.md#build-and-test-locally) y el [proceso de publicación](docs/releasing.md).

El núcleo de escritorio se distribuye bajo la [licencia MIT](LICENSE). El nombre y el logotipo se rigen por la [política de marcas](TRADEMARKS.md).
