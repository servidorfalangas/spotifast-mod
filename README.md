# Spotifast mod

Una versión de [Spotifast](https://github.com/crmne/spotifast) hecha para que se
parezca más a Spotify. Spotifast es un cliente de Spotify nativo, escrito en
Rust, que va más rápido que la app oficial. Este repositorio le añade el mod y
publica cada día una versión para Windows.

**Hace falta Spotify Premium** para escuchar música.

## Instalar

1. Descarga
   [SpotifastMod-Setup.exe](https://github.com/servidorfalangas/spotifast-mod/releases/latest/download/SpotifastMod-Setup.exe)
   y ábrelo. No pide permisos de administrador.
2. Sigue los pasos de la pantalla de inicio de sesión. Si te atascas, están
   explicados en la [guía de Spotifast](https://spotifast.rocks/getting-started/).

No uses los instaladores de spotifast.rocks: ponen el Spotifast original, sin
el mod.

## Qué añade

- **Aspecto de Spotify:** barra superior, paneles redondeados, biblioteca que se
  pliega en una tira de carátulas y panel «Sonando ahora» con la letra, el
  artista, los créditos y la siguiente canción.
- **Tic verde:** sale en las canciones que te gustan o que ya están en una
  playlist tuya. Al pulsarlo ves en cuáles y puedes cambiarlo.
- **Repetidas:** al añadir un álbum o varias canciones, puedes añadir solo las
  que la playlist no tiene.
- **Varias canciones a la vez:** con Ctrl y Shift, también en las populares de un
  artista, el buscador e Inicio.
- **Perfiles** como los de Spotify: el de tus amigos, con sus playlists públicas,
  sus artistas recientes, sus seguidores y a quién siguen, y el tuyo, con lo que
  más escuchas este mes.
- **Estadísticas:** lo que escuchas, con tu historial de Spotify o tu cuenta de
  [stats.fm](https://stats.fm).
- **Temporizador de apagado:** por minutos o al acabar la canción.

## Actualizaciones

Spotifast busca una versión nueva cada vez que se abre, y la usa al reiniciar.
En **Ajustes** puedes:

- buscarla a mano, con «Buscar actualizaciones»;
- desactivar que la busque o que la instale sola;
- volver a la versión anterior, si la nueva te da problemas.

Si una versión nueva se cierra tres veces seguidas nada más abrirse, vuelve sola
a la anterior. Y si no arranca de ninguna forma,
[`pc/Buscar actualizacion ahora.bat`](pc) descarga la última.

## Tus datos

Todo se queda en tu ordenador: el mod solo habla con Spotify, con GitHub para
las actualizaciones y con stats.fm si conectas tu cuenta. Para el tic verde
guarda qué canciones hay en tus playlists, en `mod-playlist-songs.json`, y para
no pedírselos a Spotify cada vez, el nombre y la foto de tus amigos y de los
dueños de playlists, en `mod-names.json`, que se borra al cerrar sesión. Lo demás
es como en Spotifast: [privacidad](https://spotifast.rocks/privacy/).

## Cómo está hecho

El código del mod vive en `src/`, sobre la versión de Spotifast que dice
`UPSTREAM_BASE`. Los archivos nuevos se llaman `mod_*.rs`, y los cambios en los
demás llevan un comentario que empieza por `Mod:`.

Cada día, y con cada cambio en `main`,
[el workflow](.github/workflows/spotifast-mod.yml) pone el mod sobre la última
versión estable de Spotifast, pasa los tests, compila para Windows y publica el
resultado. Si algo falla no publica nada, y todos siguen con la versión que
tienen. Un pull request pasa por lo mismo sin publicar.

Si un día el mod no encaja con una versión nueva, el error del workflow dice en
qué archivos. Para verlo en tu ordenador:

```sh
git clone https://github.com/crmne/spotifast ../spotifast
tools/mod-aplicar.sh ../spotifast v0.18.0
```

Para ver la interfaz sin cuenta de Spotify:

```sh
cargo run --features demo -- --demo --demo-language es
```

## Créditos

Spotifast es de [Carmine Paolino](https://github.com/crmne) y sus
colaboradores, con licencia [MIT](LICENSE), la misma del mod. Ni Spotifast ni
este mod tienen relación con Spotify, que es una marca de Spotify AB.
