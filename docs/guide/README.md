# The beginner's guide and the clips of the README

Everything that the guide and the animations are made of, so that a new function gets its page and its clip without starting
from nothing.

| | |
| --- | --- |
| `texts.toml` | the words of the guide, page by page, each in English, Russian, Chinese, Spanish and Thai |
| `pictures/LANG/` | the screens of the app in each language, and `marks.json`: where on a picture its numbers stand |
| `build.py`, `guide.css` | make the five PDF files from them |
| `studio/` | films the screens of the app without a tablet: new pictures for the guide and the store page (`fastlane`), new clips for `docs/media/LANG/` |
| `studio/captions.toml` | the words of the clips |

The PDF files are not kept in the repository. They lie beside the APK of a release, and the READMEs link to them there.

## Make the PDF files

On GitHub: *Actions* → *Guide* → *Run workflow*; the five files are the artifact `SikkatuCAD-guide` of the run, together with the
text of the release. It also runs by itself after a change in this folder and on every version tag.

On a computer with Chrome and Python 3.11 (Debian and Ubuntu name the packages like this):

```bash
sudo apt install fonts-inter fonts-noto-cjk fonts-noto-core qpdf
pip install -r docs/guide/requirements.txt
python3 docs/guide/build.py            # or: build.py ru en
```

The files come into `docs/guide/out`. `build.py --check` only looks whether every word, button and picture is there;
`build.py --preview` also makes the picture of the guide in the READMEs, `docs/media/LANG/guide.avif` (it needs `poppler-utils`).

## Change a page, or add one

1. A page is a `[[page]]` in `texts.toml`; the top of that file tells its little markup. Every text is there in five languages, one
   below the other.
2. A button is written `[[key]]`, `key` being the name of its string in `app/src/main/res/values`. The guide takes its name from the
   app, so nothing has to be done here when a button is renamed. (Its picture is another matter: film it again.)
3. A step gets its number on the picture from `marks`: the places are counted from 0, in the order of `marks.json`.
4. Build it and look at the page: what does not fit is cut off.

A new picture needs a block `page("NAME")` in `studio/scenes/Guide.kt`: what the finger does to get there, then
`still("NAME", ...)` with the views or places that the steps speak of.

## Film the pictures and the clips again

No tablet and no emulator is needed: the real screens of the app run on a computer, as they do in the tests of the screens
(`ScreenTest`), Android's own graphics draws them, and Mesa draws the 3D views without a graphics card. It was made and tried on
Ubuntu 24.04 with two processor cores; nothing of it runs in CI.

```bash
sudo apt install openjdk-21-jdk gcc ffmpeg poppler-utils libegl-dev libgles-dev libgl1-mesa-dri fonts-inter fonts-noto-cjk fonts-noto-core
pip install -r docs/guide/studio/requirements.txt
python3 docs/guide/studio/studio.py setup            # once: the libraries, 800 MB, into ~/.cache/sikkatucad-studio
python3 docs/guide/studio/studio.py app              # after every change of the app or of the scenes; needs cargo
python3 docs/guide/studio/studio.py pictures ru      # or only some pages: pictures ru loads results
python3 docs/guide/studio/studio.py clips ru         # or only some clips: clips ru draw
python3 docs/guide/studio/studio.py hero ru          # the animation at the top of the README
```

One language takes about ten minutes for the pictures, a quarter of an hour for the clips, and three minutes for the first animation.
Without names `pictures` plays every page in one go. The house with its reinforcement is heavy (1.4 million triangles): when the computer
has less than 8 GB of memory, name the pages of the chapter "Reinforced concrete" one by one.

**The demo files are not here.** The scenes play in one house, which is not part of this repository; the owner of the project keeps it as
`SikkatuCAD-demo.zip`. Unpack it into `~/sikkatucad-demo`, or name the folder with `--demo`. For each language it has the house
with its loads and results (`house/`), the same furnished and with ducts (`furnished/`), two versions of it (`versions/`), its plans
(`plan/`, as a PDF too), a sketch with variants (`sketch/`), and the house with its reinforcement (`rebar/`). Do not commit them.

A clip is a list of scenes in `studio/captions.toml` with the words that come up in it; the scenes are in `studio/scenes/Clips.kt`.
The films stay in `~/.cache/sikkatucad-studio/films`, as MP4 too, for places that show no AVIF.

## Before a release

- Film again what looks different now, build the guide, and look through its pages.
- When the guide has changed, the links in the five READMEs go to the files of the new release: put its version into
  `releases/download/vX.Y.Z/SikkatuCAD-guide-LANG.pdf`, and run `python3 tools/sync_readme.py`.
- Put the five PDF files beside the APK of the release (`docs/FDROID.md`, the checklist).
