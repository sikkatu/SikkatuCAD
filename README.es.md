# SikkatuCAD

[English](README.md) | [Русский](README.ru.md) | [中文](README.zh.md) | [ไทย](README.th.md)

![SikkatuCAD](docs/readme-image.jpg)

**La casa en tus manos: sus planos, su modelo 3D y su cálculo, en la tableta o el teléfono.** SikkatuCAD abre, dibuja y edita archivos **DXF**, **DWG** e **IFC**. Es gratis y de código abierto, sin anuncios, sin cuenta y sin internet.

Interfaz: English / Русский / 中文 / Español (México) / ไทย. Con una API local, un agente de IA en el mismo dispositivo puede editar el archivo que tienes abierto.

**[Descargar la app (APK)](https://github.com/sikkatu/SikkatuCAD/releases/latest)** · **[Guía para principiantes (PDF)](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-es.pdf)** · [Chat de Telegram](https://t.me/sikkatuCAD) · [Archivos de ejemplo](https://github.com/sikkatu/samples_dxf_dwg_ifc)

<img src="docs/media/es/hero.avif" width="100%" alt="La app en una tableta: una casa se corta con el dedo, y siguen un recorrido por ella, sus cargas, los resultados de su cálculo, las varillas en el concreto, dos versiones comparadas, la cuantificación, una interferencia, un plano que se recorta y un ducto que se traza">

## Míralo en acción

Son las pantallas reales de la app, todas filmadas con una misma casa.

<p align="center">
<img src="docs/media/es/walk.avif" width="410" alt="Recorrido por la casa. Acércate a la casa, como en la calle. Entra por la puerta, de cuarto en cuarto. Sube la escalera al segundo nivel.">
<img src="docs/media/es/rebar.avif" width="410" alt="Acero de refuerzo. Ve las varillas a través del concreto. Toca una varilla: diámetro, forma, peso. Cambia la separación y se arma de nuevo.">
<img src="docs/media/es/sheets.avif" width="410" alt="Planos de taller. Un juego de planos desde el modelo. Losas, vigas, columnas: con marco y cuadro.">
<img src="docs/media/es/site.avif" width="410" alt="El armado en la obra. Qué amarrar primero y qué después. Y qué revisar antes de colar.">
<img src="docs/media/es/loads.avif" width="410" alt="Cargas de la casa. La casa pesa 511.8 t: quién carga cuánto. Qué hay en cada lugar: pisos, muros, gente. Toca: de qué se compone este número. Adónde va cada tonelada, hasta los pilotes.">
<img src="docs/media/es/analysis.avif" width="410" alt="Cálculo y diagramas. Cuánto del límite ya se usa. Cómo bajará y se flexionará la casa. Diagramas de fuerzas en vigas y columnas. Mapas de momentos en las losas.">
<img src="docs/media/es/section.avif" width="410" alt="Cortes y colores. Corte por altura: desliza el dedo. Corte en cualquier dirección. Colores por nivel y por material.">
<img src="docs/media/es/compare.avif" width="410" alt="Comparación de versiones. Dos versiones del modelo en una imagen. Qué se movió, hacia dónde y cuánto. Igual con planos DWG y DXF.">
<img src="docs/media/es/takeoff.avif" width="410" alt="Cuantificación. Todo está contado, también el desperdicio. Toca una línea: estos son sus elementos. Como tabla: ODS, XLSX o CSV.">
<img src="docs/media/es/checks.avif" width="410" alt="Revisión del modelo. ¿Un ducto atraviesa una viga? Lo encuentra. Dice hacia dónde moverlo, y lo mueve. Revisa los requisitos del cliente (IDS).">
<img src="docs/media/es/edit.avif" width="410" alt="Edición en 3D. Los elementos quedan donde tú indiques. El ducto recibe sus codos solo.">
<img src="docs/media/es/draw.avif" width="410" alt="Dibujar con el dedo. Un solo trazo recorta todo lo que sobra. La cota se saca con el dedo. El círculo de segmentos vuelve a ser círculo.">
<img src="docs/media/es/paper.avif" width="410" alt="Notas e impresión. Una nota sobre el plano. Con palabras, foto y voz. Al papel a escala exacta.">
<img src="docs/media/es/sketch.avif" width="410" alt="Tu casa con SIKKATU. Dibuja la planta con el dedo. SIKKATU envía variantes: elige una. Y regresa la casa terminada en 3D.">
</p>

## Qué hace SikkatuCAD

- **Un recorrido por la casa antes de construirla.** Entra por la puerta, ve de cuarto en cuarto, sube la escalera. Los muros te detienen, las puertas se abren, y donde el techo es muy bajo la app dice la altura libre.
- **El acero de refuerzo, visto a través del concreto.** Cada varilla con su posición, forma y peso. Cambia el diámetro o la separación y las varillas se colocan de nuevo; la revisión encuentra las que se estorban. La resistencia es cosa del ingeniero.
- **Planos de taller con un botón.** Losas, vigas, columnas, escaleras y detalles con cortes, listas, marco y cuadro de datos, en PDF o DXF.
- **El armado en la obra, paso a paso.** Qué amarrar primero y qué después, qué revisar antes de colar, y un informe con fotos. Todo sin red.
- **Las cargas y el cálculo de la casa, sobre su modelo.** Quién carga cuánto, el camino de cada tonelada hasta los pilotes, la deformación, los diagramas de fuerzas y los mapas de momentos en las losas. Un toque dice de qué se compone un número.
- **Cortes en cualquier dirección:** por altura, o a lo largo de un muro, de un piso o de un techo. Colores por nivel, por material o por cualquier número del archivo.
- **Dos versiones en una imagen.** Lo verde se agregó, lo rojo se quitó, lo ámbar cambió: en un modelo y en un plano.
- **Cuantificación con desperdicio.** Se guarda con sus fórmulas en `.ods`, `.xlsx` o `.csv`.
- **Las interferencias se encuentran y se corrigen.** Un ducto atraviesa una viga: ves dónde y cuánto, y un botón lo aparta. También revisa los requisitos del cliente (IDS).
- **Edita, no solo muestra.** En DWG y DXF: recortar, acotar, bloques, capas. En IFC: muros, puertas, tuberías y ductos con sus codos.
- **Un PDF se vuelve dibujo, y un dibujo, PDF a escala exacta. Notas con fotos y voz.** A 1:50, un metro son 20 mm en la hoja.
- **Todo se queda en tu dispositivo.** La app no se conecta a internet, no pide cuenta y no muestra anuncios. Todo su código fuente está aquí.

## Guía para principiantes

[56 páginas con imágenes](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-es.pdf): qué tocar y qué resulta.

<a href="https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-es.pdf"><img src="docs/media/es/guide.avif" width="100%" alt="Páginas de la guía para principiantes"></a>

[Español](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-es.pdf) · [English](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-en.pdf) · [Русский](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-ru.pdf) · [中文](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-zh.pdf) · [ไทย](https://github.com/sikkatu/SikkatuCAD/releases/download/v1.6.0/SikkatuCAD-guide-th.pdf)

## Todas las funciones

### Dibujos (DXF / DWG)

<details>
<summary>La lista completa</summary>

- **Abrir y ver** dibujos de construcción (fachadas, plantas, cortes), en 2D y 3D;
- **Seleccionar** un objeto con un toque y ver sus propiedades (capa, color, tipo de línea, grosor de línea, geometría y
  longitud, perímetro o área); cualquier objeto, incluidos textos, bloques, cotas y sombreados, se resalta con su contorno;
- **Editar**: mover (el objeto se queda como sombra donde va, el desplazamiento se muestra en vivo y se puede escribir), girar, escalar, copiar (también como una fila de copias), reflejar, descomponer, borrar;
  cambiar capa, color, tipo de línea y grosor de línea; editar texto; editar coordenadas, radio, ángulos y vértices de polilíneas;
- **Recortar, alargar, redondear o cortar una esquina, línea paralela, estirar, reflejar**: mientras el dedo está en la hoja, en
  rojo se ve lo que se va y en verde lo que aparece; al levantar el dedo queda hecho. Un solo trazo sobre muchas líneas las
  recorta o las alarga todas; una lupa muestra el lugar que tapa el dedo;
- **Muchos objetos a la vez**: elígelos con un marco, con toques o todos los parecidos, y luego muévelos, gíralos, cópialos,
  únelos, bórralos o cambia su capa y su color en un solo paso;
- **Cota de un objeto**: toca una línea, un arco o un círculo y jala la cota hacia afuera: longitud, radio, diámetro, longitud del
  arco, o el ángulo o la distancia entre dos líneas;
- **Buscar y reemplazar texto** en rótulos, atributos, tablas y bloques; **contar bloques**, también los que están exactamente uno
  sobre otro, con su tabla;
- **Círculos y arcos hechos de líneas**: algunos programas guardan cada curva como una cadena de líneas cortas; un toque
  elige el círculo o el arco completo, con su medida y su centro, y un botón lo convierte en uno real, o todos a la vez,
  también dentro de los bloques;
- **Dibujar** (en vivo: la figura se ve bajo tu dedo antes de agregarla): línea, polilínea, rectángulo,
  polígono, círculo (también por 2 o 3 puntos), arco (también por 3 puntos), elipse, texto, texto de varias líneas, punto, cota,
  directriz con nota; las coordenadas y medidas exactas se escriben en el panel **Números**;
- **Lápiz inteligente**: un trazo a mano alzada se convierte en línea, círculo, rectángulo o polilínea;
- **Bloques**: insertar un bloque o crear uno con el objeto seleccionado;
- **Empezar un dibujo nuevo**: es un archivo `.dxf` de verdad en `Drawings/` (aparece en Archivos → Recientes y se guarda solo mientras dibujas);
  "Mis dibujos en ZIP" guarda en un solo archivo todo lo que hiciste en la app: al desinstalarla, Android borra también esos archivos;
- **Croquis de casa para Sikkatu**: un dibujo nuevo puede ser el croquis de tu casa: el terreno, los cuartos con sus nombres,
  puertas, ventanas, la escalera, la entrada y el norte, nivel por nivel en las capas acordadas; las áreas y las medidas de los lados se
  escriben en la pantalla; un cuarto se mueve, gira y se copia con su nombre, puertas y ventanas, y un nivel se copia al siguiente; "Revisar croquis" dice lo que Sikkatu no podría leer y "Enviar a Sikkatu" primero lo revisa y lo pone en la carpeta del proyecto como `sketch.dxf`, o lo pasa a cualquier app con "Compartir…"; espacios de 15 tipos, entre ellos el comedor y la escalera;
- **Fondo para calcar**: una foto, un escaneo o una página de PDF va debajo del dibujo, una por cada nivel del croquis; una línea
  sobre una medida conocida le da escala y la endereza, y tú calcas el plano; la imagen se queda en la app y no se escribe en el dibujo;
- **Un PDF como dibujo**: un plano que un programa imprimió en PDF se abre con líneas, arcos, rellenos y textos de verdad, en sus
  capas, para medir y editar; la escala se lee de la página, se escribe o sale de una medida que conozcas;
- **Buscar muros y cuartos** en el plano de otra persona o que llegó en PDF: muros, puertas, ventanas y cuartos con sus áreas quedan
  encima, un toque quita lo que sobra y un botón hace con lo demás un croquis de la casa;
- **Respuesta para Sikkatu**: en una hoja con variantes de un plano pones estrellas, eliges cuál construir y escribes comentarios en
  lugares del plano; la respuesta queda junto a la hoja o se envía a cualquier app;
- **Capas**: crear, mostrar / ocultar, congelar, cambiar de color, borrar una capa vacía; la capa de los objetos nuevos se elige en el panel de dibujo;
- Se dibujan **sombreados** (relleno y líneas de patrón), **tablas** y cotas con flechas y números;
- **Grosores de línea**: las líneas se dibujan con el grosor que les da el archivo (se cambia en el panel Vista);
- **Traducir textos** (TEXT / MTEXT / ATTRIB) entre **cualquier idioma** (agrega los idiomas que quieras en el panel):
  exportar los textos a JSON → traducir → importar de vuelta al dibujo;
- **Mediciones**: distancia, ángulo, área, con ajuste a extremos, puntos medios, centros, nodos, intersecciones y el
  punto más cercano (el tipo de ajuste se nombra en pantalla); un dedo apunta, una ventanita junto a él muestra los números
  en vivo y al levantar el dedo se pone el punto; medidas totales del dibujo; exportar la vista a PNG;
- **Texto en cualquier escritura**: el texto de dibujos y modelos se compone para cualquier escritura para la que el dispositivo
  tenga fuentes (el tailandés y las escrituras de Europa, el Cáucaso y Medio Oriente vienen integrados);
- **El texto donde lo pone el archivo**: texto centrado y alineado a la derecha, texto de varias líneas por su punto de
  inserción y su ancho, con la altura que dice el archivo en cualquier zoom (un texto demasiado chico para leerse es un marco delgado);
- **Hojas**: «Modelo / hojas» muestra una hoja del dibujo como AutoCAD: su marco y cuadro de datos, y el modelo a través
  de cada ventana gráfica a su escala, recortado en la ventana (sin las capas congeladas en ella); en la hoja puedes medir
  en unidades de papel, elegir un objeto y mostrarlo en el modelo;
- **PDF e impresión a escala exacta**: un marco de papel queda sobre el dibujo y se mueve con un dedo; a 1:50 un metro mide
  20 mm en la página, y la regla de 100 mm al pie muestra si la impresora respetó la escala; de A0 a A5, de Carta a ARCH E, y
  un dibujo grande también en varias páginas con marcas para pegarlas; las hojas del dibujo una por una o todas en un archivo;
  a color, en negro o en gris; el texto se puede buscar, las capas se apagan y un lector de PDF que mide conoce la escala;
- **Notas sobre un dibujo**: en un punto, una nube, una flecha o una línea a mano escribes qué está mal, con fotos (se puede
  dibujar sobre ellas), tu voz, quién lo hace y para qué día; respuestas, "listo" y una lista de todas las notas; quedan junto
  al dibujo, que no cambia, y salen como PDF con una imagen de cada lugar o como BCF 2.1 o 3.0;
- **Deshacer / rehacer** con dos botones sobre la hoja y **guardar** como DXF o DWG.
- **Íconos y sugerencias**: cada botón tiene un ícono (sin puntos suspensivos en las etiquetas) y una sugerencia al mantenerlo presionado;
  el README completo se puede leer en la app (EN / RU / ZH / ES / TH).

</details>

### Modelos IFC

<details>
<summary>La lista completa</summary>

- **Abrir y ver en 3D** (OpenGL ES 3.0): orbitar, desplazar y hacer zoom, ajustar la vista ("Todo"), corte por altura (los muros muestran sus capas con los colores de sus materiales), tocar un elemento para ver sus propiedades; "Datos" da sus números (longitud, área, volumen, capas de un muro; área y volumen de un cuarto; la longitud de una ruta); un toque junto a una columna delgada la selecciona, y una lista con búsqueda encuentra cualquier elemento por nombre, marca, nivel o tipo;
- **Recorrido por la casa** antes de construirla: desde la puerta de entrada por los cuartos y escaleras arriba, con los ojos a 1.6 m del piso. Las puertas se abren, los muros detienen, y donde no pasa la cabeza se dice la altura; a los niveles y cuartos también se llega desde una lista;
- **Ver lo importante**: ocultar un nivel, un tipo de elementos o un solo elemento, o dejar solo ese; colorear el modelo por nivel, material, tipo, una medida tomada por la app o cualquier propiedad del archivo; los números llevan escala con leyenda, un límite propio y el número sobre cada elemento (cuánta de su resistencia usa cada trabe, si un cálculo lo escribió en el archivo), un toque en un escalón deja solo sus elementos y lo coloreado se guarda como tabla; un corte vertical o inclinado paralelo al muro, piso o techo que tocas, junto con el corte por altura;
- **Modelo 3D nuevo** desde cero, con niveles: es un archivo en `Drawings/` y se guarda después de cada cambio;
- **Traducir textos**: los nombres, descripciones y propiedades de texto de los elementos van a un archivo de traducción y regresan (igual que en los dibujos), y se guarda una copia del modelo por idioma; los **Ajustes** también están en la barra de esta pantalla;
- **Editar**: cambiar atributos y propiedades directamente en el panel de propiedades (con los conjuntos de propiedades y cantidades estándar de IFC2X3, IFC4 e IFC4X3 y sus valores permitidos), mover, girar, copiar, borrar, elegir de una lista otro tipo u otro nivel;
- **Mover, copiar y girar con sombra**: una sombra translúcida muestra a dónde va el elemento y una tarjeta muestra los números en vivo y los acepta escritos; un dedo lleva la sombra sobre el piso o hacia arriba y abajo por su eje Z, que se dibuja en la pantalla; no se escribe nada antes de "Aplicar";
- **Muros**: los muros se unen en sus extremos y costados con esquinas a inglete; un muro se dibuja por su línea central o por una cara y está hecho de capas de materiales en milímetros (tipos de muro listos o propios); un muro se puede dividir; los muros unidos a un muro que se mueve lo siguen; los muros de otros programas (Sikkatu, ArchiCAD …) se pueden adoptar y luego se unen y siguen como los propios;
- **Cuartos, losas y escaleras**: cuartos encontrados a partir de los muros, con número, nombre, área, perímetro y volumen; losa, piso y plafón por cuarto; copia de un nivel; escaleras rectas, en L y en U según las normas de Tailandia o Rusia, con el vano en la losa de arriba;
- **Puertas, ventanas y vanos**: deslizarlos por el muro, cambiar la medida de un vano y cómo abre una puerta, mover un muro de lado respecto a su eje junto con sus vanos y lo que los llena;
- **Agregar**: niveles, muros, losas, castillos, trabes, vanos, puertas, ventanas y elementos de cualquier clase IFC4; una **paleta de elementos listos** con imágenes (equipos, tuberías, ductos, muebles de baño, eléctricos, muebles, tipos de muro) y una paleta propia desde un archivo; los equipos se cuelgan en los muros o bajo los plafones y se mueven con ellos;
- **Tuberías, ductos y charolas**: rutas trazadas con toques, que giran solo con los codos que el sistema de verdad tiene, desde el "+" de un puerto libre o desde una te puesta en un tubo; "Buscar el camino" lleva la ruta hasta el equipo que toques, rodeando columnas, trabes y escaleras; sistemas, "Mostrar red" y "Revisar redes", que también conoce la pendiente de los desagües, el agua fría y caliente y los muebles sin agua o sin desagüe;
- **Vanos y camisas para rutas**: se abren vanos donde las rutas atraviesan muros y losas y siguen a la ruta cuando se mueve; camisas para agua, drenaje y líneas de refrigerante; la tabla de vanos (CSV); **hojas de muros para la fábrica** (DXF) con los vanos, camisas, marcas y cotas;
- **Cuantificación**: muros, losas, techo, ventanas, puertas, estructura, varillas por clase y diámetro, tuberías y ductos del modelo o de un nivel por tipo, material y medida: piezas, metros, m² y m³, y cuánto comprar con desperdicio; un toque resalta los elementos; se guarda como tabla con fórmulas en el formato abierto OpenDocument (`.ods`), en `.xlsx` o `.csv`;
- **Armado** en losas, muros, columnas, vigas, zapatas y escaleras (rectas o con descansos) de cualquier modelo con los diámetros y separaciones que tú das, con varillas extra sobre las columnas en que se apoya una losa; las varillas rodean los huecos y se colocan de nuevo cuando cambia el concreto; el resultado se puede revisar con el SP 63. La app no calcula la resistencia: un ingeniero confirma los números;
- **Hojas con marco y cuadro de datos** desde cualquier modelo, en un PDF y como planos DXF: los datos generales con la relación de planos, la planta de cada nivel (muros cortados, ejes, tres filas de cotas, marcas de puertas y ventanas, áreas de cuartos, la tabla de vanos), las tablas del acero de refuerzo. **Planos de armado** con un botón: plantas de ubicación con marcas, cada columna, trabe, muro, losa y escalera con sus varillas, cortes, separaciones y cotas, especificaciones y acero por marcas, planos de cimbra con su área y el concreto por pedir, colados con juntas donde la norma las permite y varillas traslapadas en ellas, placas y anclas ahogadas con su plano de taller, detalles de las uniones; los elementos iguales son un solo plano y en los planos está cada varilla del modelo. Las hojas listas de SIKKATU y de otros programas entran en el mismo juego y reciben número; las que están junto al modelo las encuentra el programa, y cada una dice qué tiene el modelo de otra forma. Los números de las hojas son enlaces, en la pantalla y en el PDF; al tocar un muro o una ventana en una hoja se ve en 3D, y un elemento del modelo muestra su lugar en las hojas. El cuadro de datos es el de ГОСТ Р 21.101-2026 o el suyo. Si el modelo cambia, la hoja avisa que no está al día y se actualiza con lo que usted escribió en ella; **horas de sol** en cada ventana en un día, con la sombra de la propia casa;
- **Armado en obra**, sin internet: todos los elementos con varillas en el orden en que se construye la casa, cada uno armado paso a paso: qué se coloca primero, cuántas varillas de cada posición y una imagen de cada paso en el modelo. Antes del colado se revisan de cinco a ocho puntos con los números del modelo y sus tolerancias; cada respuesta es una nota con fotos y tu voz, y si el modelo cambia queda marcada como anterior. Donde el cálculo de SIKKATU dice cuánto cuesta un error, ese lugar va primero. El informe es un PDF con imágenes y fotos; nombres, fechas y firmas quedan en blanco;
- **Comparar versiones**: dos versiones de un modelo (.ifc) o de un dibujo (.dwg, .dxf) en una sola imagen: lo agregado en verde, lo eliminado en rojo, lo cambiado en ámbar, donde estaba y donde está. Una edición es un renglón: un muro movido con su puerta, los muros que terminan en él y las áreas nuevas de los cuartos; un toque lleva al lugar. «Este archivo como está guardado» muestra lo que todavía no guardas; la lista se guarda como tabla (`.ods` o `.xlsx`);
- **Interferencias**: tuberías, ductos y charolas que entran en vigas, columnas, muros o entre sí, también entre dos archivos (estructura e instalaciones). Un tramo recto es un renglón: cuánto entra, en qué parte de la viga y cuánto hay que bajarlo, subirlo o recorrerlo para que no toque nada a su alrededor, con un botón que lo hace; "Así debe ser" saca de la lista para siempre lo aceptado; se guarda como tabla o como notas (BCF);
- **Requisitos (IDS)**: el modelo contra un archivo de requisitos del cliente (`.ids`, el estándar abierto de buildingSMART) o contra la "Revisión básica de una casa" incluida: qué falta y dónde, y lo que falta se llena en todos los elementos a la vez; se guarda como tabla o como notas (BCF);
- **Cargas de la casa**: SIKKATU las escribe junto a su modelo (`model.loads.json`) y el botón "Cargas" las muestra encima: quién carga cuánto, qué hay en cada lugar y por dónde baja cada tonelada hasta los pilotes; por estados de carga, combinación y nivel; al tocar se ve de qué se compone un número y según qué documento; se guarda como tabla;
- **Resultados del cálculo**: SIKKATU los escribe junto al mismo modelo (`model.results.json`) y el botón "Cálculo" los muestra: qué parte del límite usa cada elemento, cómo baja y se flexiona la casa, los diagramas de fuerzas en vigas y columnas, los mapas de momentos en losas; en el peor caso o por combinación y nivel; al lado se dice qué no ha revisado el cálculo; se guarda como tabla; «Errores de obra» colorea la casa según lo que aún soportaría cada elemento si se olvida una varilla, si los estribos quedan al doble de separación, si se pisan las varillas superiores o si el concreto sale más débil: los lugares más delicados van primero.
- **Revisar modelo**: muros que se cruzan, separaciones cortas, traslapes, rutas sin vano, la altura libre de las escaleras, cuartos a los que no se puede llegar, una puerta bloqueada por muebles; un toque en un hallazgo resalta sus elementos;
- **Notas** (BCF 2.1 o 3.0) sobre un elemento, con una imagen de la vista, fotos y tu voz, que leen otros programas BIM; chinchetas con número en los elementos de las notas abiertas, un toque abre la nota;
- **Resaltar y aislar**: los elementos que otro programa pidió mostrar se pintan y el resto se atenúa, o solo se quedan ellos; el botón "Todo" regresa todo el modelo;
- **Medir en el espacio**: distancia (con el desplazamiento en X, Y y Z, la longitud en planta y la pendiente), ángulo y área; un dedo apunta al modelo, una ventanita junto a él muestra los números y al levantar el dedo se pone el punto;
- **Herramientas a la mano**: las herramientas de Editar pueden quedar como una franja de íconos a la derecha;
- **Deshacer / rehacer** y **guardar** como IFC.

</details>

### Intercambio con otros programas

<details>
<summary>La lista completa</summary>

- **Bandeja de entrada** (Ajustes; mientras hay algo nuevo aparece un botoncito con un número en el encabezado): las carpetas que
  los programas y agentes dejan en la carpeta de intercambio de la app, las más nuevas primero, marcadas *nuevo*, *actualizado* o *piden mostrarlo*;
  un archivo se abre donde está, no como copia; la app borra una carpeta 30 días después de su archivo más nuevo, salvo que hayas guardado ediciones en ella, y los archivos sueltos después de un día;
- **Guardar** un archivo de una carpeta: el resultado se escribe junto a él como `NAME.edited.EXT` con un **pasaporte de edición**
  `NAME.edited.json` (qué se cambió, paso a paso; el registro sigue cuando vuelves a abrir el archivo guardado);
  las ediciones de otro día quedan al lado (`NAME.edited-2.EXT`);
  el original no se toca;
- **Archivo cambiado por otro programa mientras está abierto** (un dibujo o un modelo IFC): sin tus ediciones se vuelve a leer
  sin avisar; con ediciones la app pregunta "Abrir la nueva versión" o "Conservar la mía";
- **Mostrar en el modelo**: de un elemento de dibujo con GlobalId al mismo elemento en el modelo IFC de la misma carpeta;
- un programa puede pedirle a la app que muestre un elemento: la app abre el archivo y lo selecciona; también puede resaltar o
  aislar elementos por su GlobalId, en un modelo IFC y en una hoja de dibujo ("Mostrar todo" regresa todo).

</details>

### Para agentes de IA

<details>
<summary>La lista completa</summary>

- **API opcional para agentes de IA** (apagada por defecto): un agente en Termux o PRoot, un script o `adb` puede leer, buscar, medir, generar imágenes y **editar**
  modelos IFC y dibujos, tanto archivos como el documento que tienes abierto en la app. La API es JSON por la línea de comandos `cadtool`,
  un Intent o HTTP en `127.0.0.1`, con un token. No hay servidor MCP integrado: la API es JSON simple y
  se describe en [docs/API.md](docs/API.md).
- La misma API cubre las carpetas de intercambio (`FOLDER/NAME`) con hashes de archivos, el pasaporte de edición, `show` (abrir, seleccionar,
  resaltar, aislar) y operaciones que buscan puntos de un dibujo y se ajustan a ellos (`pick_at`, `snap_at`, `measure_points`);
  un modelo en resumen para un agente (`summary`), `model_check` y un modelo completo construido en una sola solicitud.

```bash
cadtool call FZK-Haus.ifc '{"op":"find","selector":"IfcWall"}'
cadtool call plan.dxf '{"op":"bbox"}'
```

</details>

## Archivos de ejemplo

Modelos reales de edificios (IFC) y dibujos (DWG, DXF) para probar la app están en el repositorio [samples_dxf_dwg_ifc](https://github.com/sikkatu/samples_dxf_dwg_ifc): una casa dúplex y una clínica con arquitectura, estructura e instalaciones, la casa FZK, dibujos con decenas de tipos de entidades. Solo hay archivos que sus autores permiten compartir, cada carpeta con su fuente y su licencia. Descarga un archivo y ábrelo en la app.

## ¿Te falta una función?

Si ves una opción de pago en un competidor de código cerrado, avísanos: la haremos de código abierto y la mantendremos gratis. Abre un [issue](https://github.com/sikkatu/SikkatuCAD/issues) o escribe en el [chat de Telegram](https://t.me/sikkatuCAD).

## Privacidad

La app **no envía nada a internet**. Todas las operaciones de dibujo se hacen en el dispositivo.
Puedes comprobarlo tú mismo: todo el código fuente está en este repositorio.

La app declara el permiso `INTERNET` por una sola razón: la **API para agentes** opcional (apagada por defecto,
consulta [docs/API.md](docs/API.md)) escucha en `127.0.0.1`, y Android solo lo permite con este permiso.
La app no hace ninguna conexión de salida y el servidor no se puede alcanzar desde la red.

El micrófono (`RECORD_AUDIO`) funciona solo mientras grabas una nota con tu voz, y la app pide permiso la primera vez.

## Compilación

```bash
git clone https://github.com/sikkatu/SikkatuCAD.git
./gradlew assembleDebug
# APK: app/build/outputs/apk/debug/app-debug.apk
```

Requisitos: JDK 17, Android SDK 34. Motor DWG nativo (Rust):

```bash
cd rust-bridge
cargo build --release --target aarch64-linux-android --lib
# copia libcadbridge.so a app/src/main/jniLibs/arm64-v8a/
```

## Licencia

SikkatuCAD es software libre bajo la [GNU Affero General Public License v3.0 o posterior](LICENSE) (AGPL-3.0-or-later).
Puedes usarlo, modificarlo y redistribuirlo. Las versiones modificadas que distribuyas u ofrezcas por una red deben publicarse con su código fuente bajo la misma licencia.
Los nombres "Sikkatu" y "SikkatuCAD" y el logotipo del cono son marcas y no están cubiertos por esta licencia (consulta [NOTICE.md](NOTICE.md)).
Componentes de terceros: [NOTICE.md](NOTICE.md).
