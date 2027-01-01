<p align="center">
  <img src="docs/brand/openglance.svg" width="100" height="100" alt="OpenGlance">
</p>

<h1 align="center">OpenGlance</h1>

<p align="center"><strong>Transcripción en directo y respuestas para tus reuniones en Mac</strong></p>

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · **Español**

OpenGlance es un asistente de reuniones para macOS. Sigue la transcripción en directo, pregunta sin salir de la llamada y vuelve a las palabras originales desde las notas. Para la siguiente reunión, selecciona una serie y recupera el resumen que ya revisaste. Puedes ejecutar tanto el reconocimiento de voz como el modelo de chat en tu Mac sin crear una cuenta de OpenGlance.

[Sitio web](https://openglance.zczy318.com) · [Ver los pasos de instalación](#setup) · [Guía de uso](docs/guide.md) · [Series de reuniones](docs/meeting-series.md) · [Hoja de ruta](ROADMAP.md) · [Versiones](https://github.com/andrewdeng318/OpenGlance/releases) · [Contribuir](CONTRIBUTING.md)

**¿Eran 20 o 30 participantes en la prueba? ¿Quién recoge los comentarios antes del viernes?** Así puedes seguir el rastro de una decisión a lo largo de seis reuniones semanales.

<p align="center">
  <img src="docs/screenshots/live-en.png" width="565" alt="Ventana flotante con subtítulos en inglés y chino y una respuesta sobre la prueba">
</p>

> Las capturas muestran la aplicación de la rama `main` con reuniones ficticias y respuestas simuladas. La [versión preliminar](https://github.com/andrewdeng318/OpenGlance/releases/tag/v0.2.0-rc.1) solo incluye código fuente. Para probar también las funciones añadidas después, compila desde `main`.

## De una reunión semanal a la siguiente

### Elige el tipo de ayuda

Usa **Internal meeting** para preguntar cuando quieras, **Client meeting** para detectar preguntas y posibles compromisos o **Interview** para practicar una entrevista. Comprueba las fuentes de audio y decide qué guardar. Para una reunión periódica, selecciona la serie y revisa el resumen aprobado.

![Configuración de una reunión interna con procesamiento local y un resumen de la serie](docs/screenshots/start-en.png)

### Sigue la conversación en la ventana flotante

La transcripción aparece arriba y la respuesta abajo. Arrastra el separador para ajustar el espacio. **Local captions** muestra inglés y chino en paralelo. Para preguntar por una diapositiva, abre **Snap Ask** y revisa la ventana capturada y el destino antes de enviarla.

### Contrasta las decisiones con las palabras originales

**Save & End** abre la reunión guardada. Si activaste las notas automáticas locales, pulsa una marca de tiempo del resumen para comprobar la transcripción. Elige las notas o la transcripción para hacer otra pregunta. Puedes editar el resumen y reutilizarlo como contexto.

![Notas con decisiones, próximos pasos y enlaces a la transcripción](docs/screenshots/recap-en.png)

### Busca en las seis reuniones

Busca «desktop» en **Search & ask**. Selecciona dos fragmentos y pregunta cómo cambió el tamaño de la prueba. El modelo local recibe la pregunta y los fragmentos elegidos. Las referencias permiten comparar el plan inicial de 20 personas con la decisión posterior de ampliarlo a 30.

![Respuesta con referencias al plan original y al cambio posterior](docs/screenshots/search-en.png)

### Retoma las tareas pendientes

En **Actions** puedes comprobar quién se encarga de cada tarea, el plazo y la fuente. Maya recogerá los comentarios antes del viernes. La prueba de instalación está a la espera de un dispositivo. Puedes preparar un borrador de correo y revisarlo antes de enviarlo por tu cuenta.

![Tareas con responsables, plazos, motivos de bloqueo y fuentes](docs/screenshots/tasks-en.png)

### Prueba estos comandos en **Ask about this meeting**

- `/actions` — Identificar compromisos y obstáculos
- `/followup` — Redactar un correo de seguimiento
- `/agenda` — Preparar la próxima reunión

<a id="setup"></a>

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
