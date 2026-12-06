<p align="center"><img src="empaquetado/es.teseo.Teseo.svg" width="128" alt="Icono de Teseo"></p>

# Teseo

**Navegador de archivos de cristal para Hyprland** (y también GNOME, KDE y otros escritorios). Doble panel para copiar y mover de un lado a otro, vista rápida con la barra espaciadora como en macOS, etiquetas de colores, servidores SFTP con usuario y contraseña, unidades de red con un par de clics, un escáner de red visual sobre nmap, un cliente MQTT para ver y controlar dispositivos y un mapa animado del uso del disco.

Está escrito en Rust con GTK 4. En Hyprland la ventana es translúcida y el compositor la desenfoca, así que se ve como vidrio esmerilado, con la misma paleta que el resto del escritorio (Cristal, Pulso, Recorte…), y no lleva botones de minimizar ni maximizar: ahí no pintan nada. En GNOME, KDE y otros escritorios funciona igual, con un fondo casi opaco y los botones de la ventana (véase [Otros escritorios](#otros-escritorios-gnome-kde)).

![Vista rápida de código](docs/capturas/vista-rapida.png)
![Pantalla partida en rejilla](docs/capturas/pantalla-partida.png)
![Escáner de red](docs/capturas/escaner.png)
![MQTT](docs/capturas/mqtt.png)

---

## Índice

- [Características](#características)
- [Requisitos](#requisitos)
- [Compilación e instalación](#compilación-e-instalación)
- [Atajos de teclado](#atajos-de-teclado)
- [Dónde guarda las cosas](#dónde-guarda-las-cosas)
- [Cómo funciona](#cómo-funciona)
- [Estructura del código](#estructura-del-código)
- [Pruebas](#pruebas)
- [Solución de problemas](#solución-de-problemas)
- [Autor](#autor)
- [Licencia](#licencia)

---

## Características

### Archivos
- **Pantalla partida** (`F3`): dos paneles lado a lado, con una animación propia del divisor. `F5` copia y `F6` mueve lo seleccionado al otro panel; `Tab` cambia de panel; `Ctrl+=` abre la misma carpeta en los dos y `Ctrl+U` los intercambia.
- **Lista o rejilla** (`Ctrl+1` / `Ctrl+2`), con miniaturas de las imágenes en la rejilla.
- **Migas de pan** que se pulsan para subir; doble clic en el hueco o `Ctrl+L` para escribir la ruta (admite `~`, rutas absolutas y `smb://`, `sftp://`, `ftp://`…).
- **Filtro instantáneo**: basta con empezar a escribir sobre la lista. Con «subcarpetas» busca en todo el árbol.
- **Orden natural** (`foto2` antes que `foto10`), las carpetas siempre primero, por nombre, tipo, tamaño o fecha.
- **Arrastrar y soltar** entre paneles, a la barra lateral y desde o hacia otras aplicaciones (con `Mayús` se mueve).
- **Copias en segundo plano** con su tarjeta de progreso (velocidad y tiempo restante) y botón para cancelar. Nunca sobrescribe: si el nombre existe, crea «nombre (2)».
- **Renombrar** (`F2`) con el nombre seleccionado sin la extensión, y **renombrado por lotes** cuando hay varios elementos: buscar y cambiar, plantilla con `{nombre}` y `{n}`, y vista previa.
- **Papelera** (`Supr`) y borrado definitivo (`Mayús+Supr`, con confirmación).
- **Comprimir** en ZIP, TAR.GZ o 7Z y **extraer aquí**.
- **Abrir con** cualquier aplicación registrada para ese tipo, terminal en la carpeta (`F4`; en un servidor abre `ssh` ya en esa carpeta), copiar la ruta, hacer ejecutable.
- **Paleta de órdenes** (`Ctrl+K`): escribe lo que quieres hacer, una ruta, un favorito o un servidor.
- Se refresca solo cuando cambia la carpeta y recuerda los paneles, la vista y los favoritos.

### Vista rápida (Espacio)
Como en macOS: `Espacio` abre en grande lo seleccionado y las flechas pasan al anterior o al siguiente sin cerrarla.

| Tipo | Qué muestra |
|------|-------------|
| Imágenes | La imagen ajustada a la ventana y su resolución |
| Vídeo y audio | Reproductor integrado |
| PDF | Las primeras páginas y el número total |
| Código y texto | Resaltado de sintaxis (más de cien lenguajes), con números de línea |
| Office y OpenDocument | El texto de `docx`, `odt`, `pptx`, `xlsx`… |
| Comprimidos | La lista de lo que contienen |
| Carpetas | Elementos, tamaño total, etiquetas y lo último modificado |
| Lo demás | Icono grande, tamaño, permisos y lo que dice `file` |

Los archivos de un servidor se bajan a la caché antes de mostrarlos.

### Etiquetas de colores
- `Ctrl+T` (o el menú contextual) pone y quita etiquetas a la selección o a la carpeta actual.
- Cada etiqueta tiene su **color propio**; se crean escribiendo el nombre y eligiendo el color, y con clic derecho se cambia el color o se borran.
- Las carpetas etiquetadas cambian al color de su etiqueta; los archivos y aplicaciones llevan un aura de ese color alrededor del icono (y las imágenes, alrededor de la miniatura). Con varias etiquetas, la carpeta toma el color de la primera y el resto se ven como aura. En la lista hay además una barra de color a la izquierda de la fila.
- En la barra lateral, cada etiqueta lista todo lo que la lleva, esté donde esté.
- Las etiquetas siguen al archivo cuando se renombra o se mueve desde Teseo.

### Servidores SFTP
- Alta de servidores con nombre, servidor, puerto, usuario, contraseña, carpeta inicial y color.
- La contraseña se guarda en el **llavero de GNOME** (Secret Service). Si el llavero no está disponible, en `~/.config/teseo/claves.toml` con permisos `0600`.
- También entra con el agente SSH o con las claves de `~/.ssh`.
- La clave del servidor se comprueba contra `~/.ssh/known_hosts` con las reglas de OpenSSH: un servidor nuevo enseña su huella **antes** de mandar la contraseña, y una clave cambiada se rechaza siempre.
- Al pulsar un servidor se abre en el panel derecho de la pantalla partida, listo para mandar y recibir con `F5`/`F6` o arrastrando. Se puede navegar, crear, renombrar, borrar y abrir archivos remotos.

### Unidades de red
- **Conectar…** abre un diálogo con tarjetas para Windows/SMB, SFTP, FTP, WebDAV, NFS y AFP: servidor, recurso, usuario y contraseña, y listo.
- **Explorar la red** muestra los equipos que se anuncian en la red local y los monta con un clic.
- Lo montado aparece en la barra lateral con su espacio libre y un botón para desconectar; los lugares guardados se vuelven a montar con un clic (contraseña en el llavero).
- Se monta con GVfs, así que funciona como una carpeta local más.

### Escáner de red
Un nmap visual:
- Redes locales detectadas como chips (más la puerta de enlace y este equipo), o cualquier IP, rango o nombre.
- Perfiles en tarjetas grandes: descubrir equipos, rápido, completo, todos los puertos, servicios y versiones, sistema operativo, SYN sigiloso, vulnerabilidades y UDP. Ajustes finos de temporización, `-Pn`, `-sV`, `-O`, traceroute, puertos y scripts, con la orden de nmap a la vista.
- Durante el escaneo, un **radar** con barrido; al terminar, un **mapa de la red** con la puerta de enlace en el centro, cada equipo coloreado por tipo y sus puertos como satélites.
- Ficha de cada equipo: IP, MAC y fabricante, sistema, puertos con servicio y versión, y botones para abrir en el navegador o conectar por SSH.
- Exporta a JSON o XML. Si nmap no está instalado usa un motor interno (TCP y ARP).

### MQTT
- **Brokers** en tarjetas: servidor, puerto, TLS (rustls con los certificados del sistema), usuario, contraseña, identificador y suscripciones. Un clic conecta y salta al explorador; se reconecta solo si se cae.
- **Explorador de temas** en árbol, en vivo: cada tema muestra su último valor y cuántos mensajes lleva, con un destello cuando llega uno nuevo; los retenidos llevan su marca.
- **Mensaje**: JSON sangrado y coloreado, texto o hexadecimal, con hora, QoS y tamaño, más el historial de ese tema.
- **Gráfica** en vivo de los valores numéricos (o de un campo del JSON), con último, mínimo y máximo y ventanas de 1, 5 y 15 minutos.
- **Panel**: fija temas como baldosas: número grande con su minigráfica, interruptor que publica en el tema de órdenes que elijas, o texto.
- **Publicar** con QoS, retenido y JSON o texto, con las últimas publicaciones a mano.
- Mensajes por segundo y botón de pausa; aguanta miles de temas sin que la ventana se resienta.

### Uso del disco
Qué ocupa espacio, a la vista:
- Tarjetas para la carpeta personal, la carpeta del panel activo y cada disco montado (con su espacio libre y una barrita de uso), o **Elegir carpeta…** para cualquier otra. También desde el menú de una carpeta: **Analizar espacio**.
- Mientras analiza, un pulso animado con el tamaño, los archivos y las carpetas que lleva y la ruta por la que va; se puede detener y quedarse con lo recorrido.
- Al terminar, un **mapa de cuadros** de cristal: cada carpeta ocupa un área proporcional a su tamaño, con un segundo nivel dentro para intuir qué hay sin entrar. Al pasar el ratón, ficha con tamaño, porcentaje y archivos; un clic **entra con un zoom animado** y las migas (o `Retroceso`) vuelven atrás. Con el botón derecho: **Abrir en Teseo**, **Analizar desde aquí** y **Copiar ruta**.
- Al lado, el resumen (total, archivos, carpetas y tiempo) y tres pestañas: **Carpetas** (con los archivos sueltos de la carpeta), **Grandes** (los archivos más grandes; un clic los muestra en su carpeta) y **Tipos**, con un gráfico de anillo por extensión.
- No cruza a otros discos montados dentro, cuenta lo que ocupa de verdad en el disco y los enlaces duros una sola vez.

### Papelera
Como la de Nautilus, y compatible con ella (la misma papelera de freedesktop.org que usan GNOME, KDE y `gio trash`):
- **Papelera** en la barra lateral muestra todo lo borrado con su **nombre original**, la **fecha de borrado** y, al pasar el ratón, **dónde estaba**. Incluye las papeleras de los discos montados.
- **Restaurar** (botón junto al título o menú contextual) lo devuelve a su carpeta; si esa carpeta ya no existe la vuelve a crear y si ya hay algo con ese nombre no lo pisa.
- Dentro de la papelera, `Supr` (o **Borrar para siempre…**) elimina lo seleccionado definitivamente, con confirmación.
- **Vaciar papelera…** lo borra todo, también desde la paleta de órdenes.
- Soltar archivos sobre la Papelera de la barra lateral (o sobre su vista) los manda a ella.

### Selector de archivos del sistema
Teseo puede ser la ventana de **Abrir** y **Guardar** de Firefox y del resto de aplicaciones que usan el portal de escritorio:
- Se activa en **Personalizar** (`Ctrl+,`) → **Explorador de archivos por defecto**. Desde entonces `xdg-desktop-portal` llama a Teseo para abrir y guardar, y **Mostrar en la carpeta** también lo abre.
- El selector es un panel de Teseo con su barra lateral, el filtro de tipos y, al guardar, el nombre del archivo.
- Solo crea lo que falta, en tu carpeta de usuario, y apunta lo que ha tocado en `~/.config/teseo/portal-instalado.json`; desactivarlo lo deja todo como estaba.

### Barra lateral
Lugares, favoritos (`Ctrl+D`; clic derecho para quitarlos), dispositivos con su espacio libre y su formato (ext4, FAT32, exFAT, NTFS…), red, servidores, etiquetas y herramientas. Clic central abre el lugar en el otro panel; soltar archivos sobre un lugar los copia allí. Se oculta con `F9`.

Si en una unidad no se puede escribir, lo dice debajo y aparece un candado. Si está montada en solo lectura, la vuelve a montar en escritura; si está en escritura pero su carpeta raíz es de root (lo normal en un USB formateado en ext4), hace tuya solo esa carpeta, sin tocar lo que hay dentro. Pide la contraseña de administrador y no se ofrece para la raíz del sistema, unidades de red ni discos que el sistema ha pasado a solo lectura por errores.

**Formatear unidad** (en *Herramientas*, en la paleta o con clic derecho sobre una unidad): borra un USB o una tarjeta y la deja con una sola partición en FAT32, exFAT, NTFS, ext4, Btrfs, XFS o F2FS (los que tengan su `mkfs` instalado), con el nombre que le pongas. En ext4 y los demás formatos de Linux la unidad queda a tu nombre. Usa UDisks2, como Discos de GNOME, y al acabar la monta y la abre. Solo aparecen unidades extraíbles: nunca los discos del sistema, ni nada con el sistema montado, swap o volúmenes LVM, RAID o cifrados abiertos. Antes de borrar enseña lo que contiene y pide marcar una casilla de confirmación.

---

## Requisitos

- Hyprland, GNOME, KDE u otro escritorio con Wayland o X11.
- GTK 4.16 o posterior, GVfs (`gvfs-backends`, `gvfs-fuse`) para las unidades de red.
- Fuente JetBrains Mono (`fonts-jetbrains-mono`). La de los iconos, MesloLGS NF, viene incluida: el .deb la instala siempre e `instalar.sh` solo si falta. Tema de iconos recomendado: Papirus-Dark.
- Opcionales: `nmap` (escáner completo), `7z` (comprimir, extraer y documentos de Office), `pdftoppm`/`pdfinfo` de poppler-utils (PDF), un terminal (kitty, Ptyxis, GNOME Terminal, Konsole…), GNOME Keyring (contraseñas).
- Rust estable (edición 2024) para compilar.

### Otros escritorios (GNOME, KDE…)

El efecto cristal necesita que el compositor desenfoque lo que hay detrás de la ventana, como hace Hyprland. Teseo lo detecta al arrancar:

- **En Hyprland**: ventana translúcida y desenfocada, sin botones de minimizar ni maximizar.
- **En los demás** (GNOME, KDE, Xfce…): el mismo diseño con un fondo casi opaco, para que se lea bien sobre cualquier cosa, y los botones de **minimizar**, **maximizar** y cerrar. Doble clic en la cabecera también maximiza.
- `TESEO_CRISTAL=1 teseo` fuerza el cristal (por ejemplo, en otro compositor que desenfoque) y `TESEO_CRISTAL=0 teseo` el fondo opaco. Los botones de la ventana dependen solo de si es Hyprland.
- **Abrir terminal** (`F4`) y el SSH del escáner usan el terminal de la variable `TERMINAL` o, si no, el primero que encuentran: kitty, Ptyxis, GNOME Terminal, Consola, Konsole, Xfce Terminal, Alacritty, WezTerm o foot.
- Para que GNOME abra las carpetas con Teseo: `xdg-mime default teseo.desktop inode/directory`.

---

## Compilación e instalación

### Paquete .deb (Debian, Ubuntu y derivadas)

Descarga `teseo_<versión>_amd64.deb` de la página de [Releases](https://github.com/Rain1971/teseo/releases) e instálalo:

```bash
sudo apt install ./teseo_0.2.6_amd64.deb
```

Instala `/usr/bin/teseo` y su entrada de escritorio. Para que sea el navegador predeterminado de carpetas y se abra con `SUPER+E`:

```bash
xdg-mime default teseo.desktop inode/directory
```

y en `~/.config/hypr/hyprland.conf`: `$fileManager = teseo`.

Para generar el paquete desde el código: `./empaquetado/deb.sh` (queda en `target/debian/`).

### Desde el código

```bash
./instalar.sh
```

Compila en modo *release*, copia el binario a `~/.local/bin/teseo` (guarda el anterior como `teseo.anterior`), instala `teseo.desktop`, lo deja como aplicación predeterminada para carpetas y cambia `$fileManager` en `~/.config/hypr/hyprland.conf` para que `SUPER+E` abra Teseo (la configuración anterior queda en `hyprland.conf.antes-teseo`).

Para volver a Nautilus como predeterminado:

```bash
xdg-mime default org.gnome.Nautilus.desktop inode/directory
```

---

## Atajos de teclado

| Atajo | Acción |
|-------|--------|
| `Espacio` | Vista rápida (flechas: anterior/siguiente) |
| `F3` | Pantalla partida |
| `Tab` | Cambiar de panel |
| `F5` / `F6` | Copiar / mover al otro panel |
| `F2` | Renombrar (por lotes si hay varios) |
| `F4` | Terminal aquí |
| `F7` o `Ctrl+Mayús+N` | Nueva carpeta |
| `F9` | Barra lateral |
| `Supr` / `Mayús+Supr` | Papelera / borrar definitivamente (dentro de la papelera, `Supr` ya borra para siempre) |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copiar / cortar / pegar (también con otras aplicaciones) |
| `Ctrl+T` | Etiquetas |
| `Ctrl+K` o `Ctrl+P` | Paleta de órdenes |
| `Ctrl+F` | Filtrar (o simplemente escribir) |
| `Ctrl+L` | Escribir la ruta |
| `Ctrl+H` | Archivos ocultos |
| `Ctrl+1` / `Ctrl+2` | Lista / rejilla |
| `Ctrl+D` | Añadir a favoritos |
| `Ctrl+=` / `Ctrl+U` | Misma carpeta en los dos paneles / intercambiarlos |
| `Ctrl+Mayús+C` | Copiar la ruta |
| `Ctrl+Mayús+S` | Nuevo servidor SFTP |
| `Ctrl+Mayús+M` | Conectar unidad de red |
| `Ctrl+Alt+1/2/3` | Archivos / escáner / MQTT |
| `Ctrl+Alt+4` | Uso del disco |
| `Alt+←` `Alt+→` `Alt+↑` `Retroceso` | Atrás, adelante, subir |
| Botones laterales del ratón | Atrás y adelante |
| `Ctrl+N` / `Ctrl+W` | Nueva ventana / cerrar |

---

## Dónde guarda las cosas

| Archivo | Contenido |
|---------|-----------|
| `~/.config/teseo/estado.toml` | Carpetas de los paneles, vista, favoritos |
| `~/.config/teseo/etiquetas.toml` | Etiquetas, sus colores y a qué rutas van |
| `~/.config/teseo/servidores.toml` | Servidores SFTP (sin contraseñas) |
| `~/.config/teseo/red.toml` | Lugares de red guardados (sin contraseñas) |
| `~/.config/teseo/mqtt.toml` | Brokers y panel de MQTT |
| `~/.config/teseo/ajustes.toml` | Apariencia y explorador por defecto |
| `~/.config/teseo/portal-instalado.json` | Lo que se ha creado al activar el selector, para deshacerlo |
| `~/.config/teseo/estilo.css` | Si existe, sustituye al estilo de serie |
| `~/.cache/teseo/` | Archivos remotos bajados para la vista rápida |

Todos se escriben con permisos `0600`.

---

## Cómo funciona

- **Interfaz**: GTK 4 con `ListView`/`GridView` sobre un único modelo con selección múltiple, así que miles de archivos se desplazan sin esfuerzo. Las carpetas se leen en un hilo aparte y una carga que llega tarde se descarta.
- **Animaciones**: transiciones CSS de GTK (entrada de carpetas, tarjetas, diálogos y vista rápida con un pequeño rebote) y animaciones propias con `add_tick_callback` (divisor de la pantalla partida, radar y mapa del escáner). En reposo no se redibuja nada.
- **Diálogos**: se dibujan dentro de la propia ventana como tarjetas de cristal, sin ventanas nuevas que Hyprland tenga que colocar.
- **SFTP**: `russh` y `russh-sftp` en Rust puro sobre un runtime de tokio propio; la interfaz espera los resultados sin bloquearse.
- **Red**: `GMountOperation` de GIO para montar y pedir credenciales; lo montado se recorre por su ruta FUSE en `/run/user/<uid>/gvfs`.
- **Llavero**: Secret Service por D-Bus directamente con GIO.
- **Vista rápida**: `syntect` para el resaltado, `pdftoppm` para los PDF, `7z`/`tar` para los comprimidos, `GtkVideo` para el multimedia.

---

## Estructura del código

| Archivo | Qué hace |
|---------|----------|
| `main.rs` | Ventana, barra lateral, acciones, atajos, menús, portapapeles, paleta de órdenes |
| `panel.rs` | Un panel: migas, lista/rejilla, filtro y búsqueda, arrastrar y soltar, miniaturas |
| `archivos.rs` | Modelo de archivo, orden natural, formatos, copias y borrados locales |
| `trabajos.rs` | Copias y movimientos en segundo plano entre local y SFTP, con su tarjeta |
| `vistarapida.rs` | Vista rápida |
| `etiquetas.rs` | Etiquetas de colores y su menú |
| `papelera.rs` | Papelera de freedesktop.org: listar, restaurar, borrar y vaciar |
| `portal.rs` | `teseo --portal`: backend del portal `FileChooser` y de «Mostrar en la carpeta» |
| `selector.rs` | La ventana de Abrir/Guardar que piden otras aplicaciones |
| `predeterminado.rs` | Activa y desactiva Teseo como selector y explorador por defecto |
| `personalizar.rs` | Apariencia: tema según el fondo, transparencia, modo respiro |
| `remoto.rs` | Cliente SFTP |
| `known_hosts.rs` | Comprobación de `~/.ssh/known_hosts` con las reglas de OpenSSH |
| `servidores.rs` | Alta de servidores, contraseñas y conexión |
| `red.rs` | Unidades de red con GVfs |
| `config.rs` | Configuración y llavero |
| `escaner.rs` | Escáner de red |
| `espacio.rs` | Uso del disco: mapa de cuadros, listas y anillo de tipos |
| `uso.rs` | Análisis del espacio: recorrido en paralelo, árbol de carpetas y reparto en cuadros |
| `mqtt.rs`, `mqtt/` | Cliente MQTT: brokers, explorador, gráfica, panel y publicación |
| `ui.rs` | Avisos, diálogos de cristal y ayudantes |
| `estilo.css` | El cristal |

---

## Pruebas

```bash
cargo test --release
```

Incluyen una prueba de extremo a extremo de SFTP contra un servidor SSH de prueba en memoria (huella nueva, contraseña errónea, subir y bajar árboles, renombrar, borrar), las copias locales y el motor del escáner.

Para revisar la interfaz sin ratón, `TESEO_PRUEBA` ejecuta pasos al arrancar, uno cada 0,9 s:

```bash
TESEO_PRUEBA="partir;ir:~/Imágenes;rejilla;sel:foto.jpg;vista-rapida" teseo
```

Pasos: el nombre de cualquier acción (`partir`, `rejilla`, `paleta`, `conectar-red`…), `ir:<ruta>`, `sel:<nombre>`, `panel:<0|1>`, `filtro:<texto>`, `siguiente` (en la vista rápida) y `mqtt:<broker>:<explorador|panel|publicar>`.

---

## Solución de problemas

**`SUPER+E` sigue abriendo Nautilus.** Comprueba `grep fileManager ~/.config/hypr/hyprland.conf` y recarga con `hyprctl reload`.

**No se pueden montar unidades de red.** Falta `gvfs-backends` o `gvfs-fuse`. Sin `gvfs-fuse` se monta pero no hay ruta local que abrir.

**Las contraseñas no se recuerdan entre sesiones.** El llavero de GNOME no está desbloqueado; Teseo las guarda entonces en `~/.config/teseo/claves.toml`.

**El escáner no ofrece todas las opciones.** Instala `nmap`. Las opciones de sistema operativo, SYN y UDP piden la contraseña de administrador con `pkexec`.

**«La clave del servidor ha CAMBIADO».** Si sabes que el servidor se reinstaló, borra su línea de `~/.ssh/known_hosts` (Teseo te dice cuál) y vuelve a conectar.

---

## Autor

**Rafael Salas**

## Colaborador

**Raúl Salas Sahuquillo**

---

## Licencia

Distribuido bajo la licencia MIT. Consulta el archivo [LICENSE](LICENSE).
