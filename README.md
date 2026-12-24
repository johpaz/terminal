# Terminal GPUI

Aplicación local para Fedora con Rust, GPUI, Alacritty y WebKitGTK. La ventana usa XWayland dentro de la sesión GNOME. El navegador se crea al abrir la primera URL.

## Inicio

Busca **Terminal GPUI** en GNOME o ejecuta `terminal-gpui /ruta/al/proyecto`. El lanzador de escritorio recupera las carpetas que tenías abiertas o, la primera vez, abre la carpeta desde la que se instaló la aplicación.

**Abrir carpeta** añade otro proyecto a la misma ventana. Con más de uno aparece arriba una pestaña por carpeta, y cada una conserva sus shells, agentes, archivos, Git, navegador y paneles. Al cambiar de pestaña, los procesos de las demás siguen en marcha. **●** indica que la carpeta tiene un agente abierto. **×** cierra la carpeta y termina sus sesiones; si hay algún programa en marcha, pide un segundo clic. Al recuperar varias carpetas, cada una abre su shell cuando la muestras por primera vez.

**↗ Ventana** abre una carpeta en una ventana independiente. Las ventanas abiertas así, o con una ruta en la línea de comandos, no se recuerdan al volver a iniciar.

Para instalar o actualizar el binario y el icono en tu cuenta, ejecuta `./install.sh`. El instalador usa Cargo, ImageMagick, desktop-file-utils y gtk-update-icon-cache.

## Desarrollo

Desde la carpeta del proyecto ejecuta `cargo run --locked -- .`. Para trabajar en otro repositorio, reemplaza el punto por su ruta o usa **Abrir carpeta**. La compilación usa las bibliotecas de desarrollo GTK 3, WebKitGTK 4.1 y las dependencias gráficas de GPUI. El selector requiere Zenity.

## Paneles

- Arrastra los separadores para cambiar los tamaños. Arrastra una pestaña hasta el encabezado de otro panel para moverla.
- **◫** y **⊟** separan la pestaña activa hacia la derecha o hacia abajo. Cuando está sola, abren una shell en el nuevo espacio.
- **−** oculta el grupo completo. Pulsa su nombre en la barra inferior para recuperarlo. **□** maximiza y **❐** restaura.
- **↗** abre el panel en otra ventana. Ciérrala para devolverlo al proyecto. Al cambiar de ventana el navegador vuelve a cargar la URL. Al minimizar y restaurar conserva la página, salvo que pase 5 minutos oculta sin reproducir sonido: entonces se cierra para liberar memoria y vuelve a cargarse al mostrarla.
- **×** termina una sesión. El número de cada una es su posición entre las abiertas del mismo tipo, así que cambia al cerrar una anterior. Los botones superiores abren procesos independientes en la carpeta del proyecto. Los agentes usan la configuración y autenticación de sus propias CLI.
- Pulsa **+ Nuevo archivo** en **Archivos**, escribe un nombre o una ruta como `src/ejemplo.rs` y pulsa **Enter**. La carpeta debe existir. Si el editor tiene cambios pendientes, el archivo se crea y la edición actual sigue abierta.
- En **Archivos**, la flecha inserta la ruta en la última terminal seleccionada. El editor abre un archivo de texto a la vez y admite hasta 2 MB.
- **Git** se actualiza cada tres segundos cuando está visible. Pulsa **Ver ›** para revisar las líneas añadidas y eliminadas. **Ampliar** muestra la comparación en dos columnas si hay espacio. Pulsa **‹ Cambios** para volver a la lista. La vista muestra hasta 500 líneas de 500 caracteres cada una. Arrastra para seleccionar, o haz doble clic para una palabra y triple clic para una línea, y pulsa **Ctrl+C** o **Copiar selección**; los números de línea no se copian. **Copiar todo** copia la comparación completa. En la lista, el clic derecho sobre un archivo copia su ruta y el clic en el historial copia esa línea.
- Arriba a la derecha se muestran la CPU y la memoria que usa la aplicación, incluido el panel Navegador. Las cifras suman todas las carpetas de la ventana. Mientras haya un agente de código abierto en ella, desde su botón o desde una shell, aparece otro medidor con su consumo y el de los procesos que abre, como los servidores MCP. La CPU se mide sobre la capacidad total del equipo. No se incluyen otras ventanas ni Ollama.
- Si la carpeta contiene varios repositorios, **Git** muestra un botón por cada uno con su rama y sus cambios. Busca hasta tres niveles de subcarpetas y omite las ocultas, `node_modules`, `target` y `vendor`. Todas las acciones se aplican solo al repositorio elegido. Cada uno conserva su propio mensaje de commit mientras la aplicación está abierta.
- **+** prepara un archivo y **−** lo retira del índice. **Preparar todos** incluye los archivos nuevos y modificados de la lista, también las eliminaciones. Revisa los archivos antes de usarlo. **Crear commit** incluye el índice completo del repositorio. **Push ↑** abre el asistente de publicación. Sin remoto, el panel propone el nombre de la carpeta y lo busca en tu cuenta de GitHub al abrir o editar el campo. Puedes conectar un repositorio por nombre, usuario/repositorio o URL. Para crear uno nuevo, escribe solo el nombre y elige Privado o Público. Confirma el destino con **Push a origin/rama** para enviar los commits y configurar el seguimiento.
- **Sugerir con IA** propone un mensaje de commit a partir de los archivos preparados, con un modelo local. Puedes editarlo antes de crear el commit y cancelar mientras se genera. No reemplaza un mensaje que hayas escrito. Los archivos de bloqueo y los diffs largos se resumen.
- En HiveCode, la rueda, el clic izquierdo y el arrastre se envían al programa cuando solicita el ratón. Usa **Mayús + arrastrar** para seleccionar texto. **PgUp** y **PgDn** en la barra de la terminal permiten navegar por páginas.
- En **Navegador**, escribe una URL o pulsa uno de los puertos para abrir un servidor que ya esté ejecutándose.
- **Agente: no / Agente: sí**, en **Navegador**, decide si los agentes de la carpeta pueden usar ese mismo navegador. Está apagado hasta que lo actives y se recuerda por carpeta. Encendido, el agente puede abrir páginas, leer su texto, ver los errores de la consola y tomar capturas de lo que tú ves. No puede hacer clic ni escribir. Las páginas de este equipo (`localhost`) no piden más permiso; para cualquier otro sitio aparece una pregunta y el permiso dura hasta cerrar la carpeta. El botón dice **● Agente mirando** mientras lo usa.

| Atajo | Acción |
| --- | --- |
| Ctrl+Mayús+O | Abrir carpeta |
| Ctrl+Mayús+RePág y Ctrl+Mayús+AvPág | Carpeta anterior y siguiente |
| Ctrl+B | Archivos |
| Ctrl+Mayús+B | Navegador |
| Ctrl+Mayús+G | Git |
| Ctrl+Mayús+Enter | Maximizar o restaurar |
| Ctrl+Mayús+D | Dividir con una shell |
| Ctrl+Mayús+T | Nueva shell |
| Tab y Mayús+Tab | Navegar hacia delante y atrás en HiveCode y otras aplicaciones de terminal con el foco activo |
| Ctrl+Tab | Siguiente pestaña del grupo |
| Ctrl+C | Copiar selección, también en la comparación de Git, o interrumpir el proceso si no hay selección |
| Ctrl+Mayús+C | Copiar selección |
| Ctrl+V o Ctrl+Mayús+V | Pegar en la terminal; si copiaste una imagen, el agente abierto la recibe |
| Ctrl+S | Guardar archivo |
| F11 | Pantalla completa |

Los atajos de GPUI funcionan con el foco en la interfaz principal. Al escribir dentro de una página, el motor web recibe el teclado.

## Configuración

En la terminal, arrastra para seleccionar, haz doble clic para seleccionar una palabra o triple clic para seleccionar una línea. Haz clic en una URL subrayada para abrirla en el navegador predeterminado. Con el clic derecho puedes copiar, pegar o copiar el enlace completo.

La aplicación guarda la distribución y la URL por proyecto en `$XDG_CONFIG_HOME/terminal-gpui` o `~/.config/terminal-gpui`. Al reiniciar se inicia la shell principal. Las demás sesiones muestran un botón para volver a iniciar el programa.

Para añadir botones crea `profiles.json` en ese directorio con un mapa de nombres a listas de ejecutable y argumentos. Por ejemplo, `{"Python":["python3","-i"]}`. Los comandos deben estar en el PATH de la aplicación o usar rutas absolutas.

Las sugerencias de commit usan `curl` y, por defecto, `qwen3.5:4b` en Ollama (`ollama pull qwen3.5:4b`). Para usar otro modelo o `llama-server`, crea `ai.json` en ese directorio con la URL base compatible con OpenAI. Por ejemplo, `{"url":"http://127.0.0.1:8080/v1","model":"gemma"}`. El diff se envía a esa URL. Con un servidor remoto o un modelo `:cloud` de Ollama, el código sale de tu equipo.

Claude, Codex y OpenCode reciben el navegador al iniciarlos con su botón, solo para esa sesión y sin cambiar su configuración. Para otros agentes, o para los que escribas en una shell, registra un servidor MCP con el comando `terminal-gpui --mcp`. Funciona solo dentro de la aplicación: usa la variable `TERMINAL_GPUI_SOCKET`, que señala un socket privado de la carpeta.

## Verificación

Ejecuta `cargo test --locked` para comprobar la distribución y las operaciones Git en un repositorio temporal dentro de target. El paquete de compatibilidad de xattr reexporta la versión actual para resolver una dependencia antigua de GPUI en Linux.
