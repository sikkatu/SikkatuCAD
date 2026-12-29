#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
"""Film the screens of the app: the pictures of the guide and the clips of the README, in five languages.

    python3 docs/guide/studio/studio.py setup          once: libraries and tools, about 1 GB
    python3 docs/guide/studio/studio.py app            after a change of the app or of the scenes: compiles them
    python3 docs/guide/studio/studio.py pictures ru    the pictures of the guide, docs/guide/pictures/ru, and those of the
                                                       store page, fastlane/metadata/android/ru-RU/images
    python3 docs/guide/studio/studio.py clips ru       the clips of the README, docs/media/ru
    python3 docs/guide/studio/studio.py hero ru        the animation at its top, docs/media/ru/hero.avif

Behind the language `pictures` takes names of pages of scenes/Guide.kt, and `clips` names of clips of captions.toml: only these
are filmed again. No tablet and no emulator is needed: the real screens of the app run on this computer as in the tests of the
screens (Robolectric), Android's own graphics draws them, and the 3D views are drawn by Mesa without a graphics card.
../README.md tells the rest.
"""

import argparse
import datetime
import json
import os
import re
import shutil
import subprocess
import sys
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent.parent
APP = ROOT / "app"
CORE = ROOT / "rust-bridge"
PACKAGE = "com.sikkatu.sikkatucad"
LANGUAGES = ("en", "ru", "zh", "es", "th")

STORE = {"en": "en-US", "ru": "ru-RU", "zh": "zh-CN", "es": "es-MX", "th": "th"}  # the folders of the store page in fastlane/
SCREENSHOTS = ("section", "loads2", "results2", "clash", "measure")  # what it shows, in this order

GOOGLE = "https://dl.google.com/dl/android/maven2"
CENTRAL = "https://repo1.maven.org/maven2"
MIRROR = "https://maven-central.storage-download.googleapis.com/maven2"  # of Maven Central, which turns away whoever asks a lot

ROBOLECTRIC = "org.robolectric:robolectric:4.14.1"  # as in app/build.gradle.kts, with what it needs:
ANDROID_TO_COMPILE = "org.robolectric:android-all:14-robolectric-10818077"
ANDROID_TO_RUN = "org.robolectric:android-all-instrumented:15-robolectric-12650502-i7"
ANDROID_GRAPHICS = "org.robolectric:nativeruntime-dist-compat:1.0.17"
AAPT2 = "com.android.tools.build:aapt2:8.5.2-11315950"  # of the Android plugin in build.gradle.kts


def run(*command, **more):
    return subprocess.run([str(c) for c in command], check=True, **more)


# -------------------------------------------------------------------------------------------------- libraries


class Libraries:
    """Files of Google's and the central Maven repository, with all that they need, in one folder."""

    def __init__(self, folder: Path):
        self.folder = folder
        folder.mkdir(parents=True, exist_ok=True)

    def file(self, coordinates: str, ending: str = "jar") -> Path | None:
        """`group:name:version` as a file; None: there is no such file. `ending` may begin with a classifier: `-linux.jar`."""
        group, name, version = coordinates.split(":")
        tail = ending if ending.startswith("-") else "." + ending
        kept = self.folder / f"{group}__{name}__{version}{tail}"
        if kept.exists():
            return kept
        path = f"{group.replace('.', '/')}/{name}/{version}/{name}-{version}{tail}"
        places = (
            [GOOGLE, CENTRAL, MIRROR]
            if group.startswith(("androidx.", "com.google.android.", "com.android."))
            else [CENTRAL, MIRROR, GOOGLE]
        )
        for place in places:
            try:
                with urllib.request.urlopen(f"{place}/{path}", timeout=300) as answer, open(f"{kept}.part", "wb") as out:
                    shutil.copyfileobj(answer, out)
            except (urllib.error.URLError, TimeoutError):
                continue
            os.replace(f"{kept}.part", kept)
            return kept
        return None

    def with_needs(self, wanted: list) -> list:
        """The files of the libraries and of everything that they need, of each the newest version that somebody asks for."""
        chosen, queue = {}, list(wanted)
        while queue:
            group, name, version = queue.pop(0).split(":")
            version = version.strip("[]").split(",")[0]
            if (group, name) in chosen and _number(chosen[group, name]) >= _number(version):
                continue
            chosen[group, name] = version
            pom = self._pom(f"{group}:{name}:{version}")
            if pom is not None:
                queue += self._needs(pom)
        files = []
        for (group, name), version in sorted(chosen.items()):
            coordinates = f"{group}:{name}:{version}"
            pom = self._pom(coordinates)
            kind = "jar" if pom is None else _text(pom, "packaging") or "jar"
            if kind == "pom":
                continue
            file = next(
                filter(None, (self.file(coordinates, e) for e in (("aar", "jar") if kind == "aar" else ("jar", "aar")))), None
            )
            if file is None:
                raise SystemExit(f"studio: {coordinates} is in no repository")
            if file.suffix == ".jar" and "META-INF/kotlin-project-structure-metadata.json" in zipfile.ZipFile(file).namelist():
                # a library for many systems has its classes for this one in a file of its own, which only Gradle's metadata names
                file = self.file(f"{group}:{name}-jvm:{version}") or file
            files.append(file)
        return files

    def _pom(self, coordinates: str):
        file = self.file(coordinates, "pom")
        return None if file is None else ET.fromstring(file.read_bytes())

    def _parent(self, pom):
        parent = _child(pom, "parent")
        return None if parent is None else self._pom(":".join(_text(parent, k) for k in ("groupId", "artifactId", "version")))

    def _words(self, pom) -> dict:
        """What `${...}` stands for in a POM."""
        parent = self._parent(pom)
        words = {} if parent is None else self._words(parent)
        for p in _inside(pom, "properties"):
            words[_tag(p)] = (p.text or "").strip()
        above = _child(pom, "parent")
        for key in ("version", "groupId"):
            words["project." + key] = _text(pom, key) or (_text(above, key) if above is not None else "")
        return words

    def _managed(self, pom) -> dict:
        """The versions that a POM and those above it name for libraries that are asked for without one."""
        parent = self._parent(pom)
        versions = {} if parent is None else self._managed(parent)
        words, part = self._words(pom), _child(pom, "dependencyManagement")
        for d in [] if part is None else _inside(part, "dependencies"):
            versions[_filled(_text(d, "groupId"), words), _filled(_text(d, "artifactId"), words)] = _filled(
                _text(d, "version"), words
            )
        return versions

    def _needs(self, pom) -> list:
        words, managed, needs = self._words(pom), self._managed(pom), []
        for d in _inside(pom, "dependencies"):
            if (
                _tag(d) != "dependency"
                or (_text(d, "scope") or "compile") not in ("compile", "runtime")
                or _text(d, "optional") == "true"
            ):
                continue
            group, name = _filled(_text(d, "groupId"), words), _filled(_text(d, "artifactId"), words)
            version = _filled(_text(d, "version"), words) or managed.get((group, name))
            if version:
                needs.append(f"{group}:{name}:{version}")
        return needs


def _tag(e) -> str:
    return re.sub(r"\{.*?\}", "", e.tag) if isinstance(e.tag, str) else ""


def _child(e, name: str):
    return next((c for c in e if _tag(c) == name), None)


def _inside(e, name: str) -> list:
    c = _child(e, name)
    return [] if c is None else list(c)


def _text(e, name: str):
    c = _child(e, name)
    return c.text.strip() if c is not None and c.text else None


def _filled(text, words: dict):
    return re.sub(r"\$\{(.*?)\}", lambda m: words.get(m.group(1), m.group(0)), text) if text else text


def _number(version: str) -> list:
    return [int(p) if p.isdigit() else -1 for p in re.split(r"[.\-]", version)]


# -------------------------------------------------------------------------------------------------- the app


class Studio:
    def __init__(self, cache: Path, demo: Path):
        self.cache, self.demo = cache, demo
        self.libraries = Libraries(cache / "libraries")
        self.made = cache / "app"
        self.films = cache / "films"
        self.core = Path(os.environ.get("CARGO_TARGET_DIR", CORE / "target")) / "ci"

    def _list(self, name: str) -> list:
        file = self.cache / f"{name}.json"
        if not file.is_file():
            raise SystemExit("studio: run `studio.py setup` first")
        return json.loads(file.read_text())

    def setup(self):
        """Fetches the libraries of the app and of its tests, the compiler of Kotlin and that of the resources."""
        gradle = (APP / "build.gradle.kts").read_text(encoding="utf-8")
        kotlin = re.search(
            r'id\("org\.jetbrains\.kotlin\.android"\) version "([^"]+)"', (ROOT / "build.gradle.kts").read_text(encoding="utf-8")
        ).group(1)
        lib = self.libraries
        app = lib.with_needs(
            re.findall(r'\bimplementation\("([^"]+)"\)', gradle) + [f"org.jetbrains.kotlin:kotlin-stdlib:{kotlin}"]
        )
        tests = lib.with_needs(re.findall(r'\btestImplementation\("((?:junit|org\.json):[^"]+)"\)', gradle) + [ROBOLECTRIC])
        lists = {
            "app": [self._opened(f) for f in app],
            "tests": [self._opened(f)["jar"] for f in tests] + [str(lib.file(ANDROID_GRAPHICS))],
            "kotlin": [str(f) for f in lib.with_needs([f"org.jetbrains.kotlin:kotlin-compiler-embeddable:{kotlin}"])],
        }
        for coordinates in (ANDROID_TO_COMPILE, ANDROID_TO_RUN):
            if lib.file(coordinates) is None:
                raise SystemExit(f"studio: {coordinates} is in no repository")
        with zipfile.ZipFile(lib.file(AAPT2, "-linux.jar")) as z:
            z.extract("aapt2", self.cache)
        (self.cache / "aapt2").chmod(0o755)
        for name, files in lists.items():
            (self.cache / f"{name}.json").write_text(json.dumps(files, indent=1))
        print(f"studio: {len(app)} libraries of the app and {len(tests)} of its tests in {self.cache}")

    def _opened(self, file: Path) -> dict:
        """The classes of a library, and of one of Android also its package and its resources."""
        if file.suffix != ".aar":
            return {"jar": str(file)}
        folder = self.cache / "opened" / file.stem
        if not folder.is_dir():
            with zipfile.ZipFile(file) as z:
                z.extractall(folder)
            inner = [folder / "classes.jar", *sorted((folder / "libs").glob("*.jar"))]
            with zipfile.ZipFile(folder / "all.jar", "w") as out:
                for part in inner:
                    with zipfile.ZipFile(part) as z:
                        for name in z.namelist():
                            if not name.endswith("/"):
                                out.writestr(name, z.read(name))
        package = re.search(r'package="([^"]+)"', (folder / "AndroidManifest.xml").read_text(encoding="utf-8")).group(1)
        res = folder / "res"
        return {
            "jar": str(folder / "all.jar"),
            "package": package,
            "res": str(res) if res.is_dir() and any(res.rglob("*.*")) else None,
        }

    def app(self):
        """Compiles the core for this computer, the app with its resources, the scenes, and the way to the graphics."""
        run("cargo", "build", "--profile", "ci", "--locked", "--features", "cli", "--lib", cwd=CORE)
        shutil.rmtree(self.made, ignore_errors=True)
        libraries = self._list("app")
        self._resources(libraries)
        self._bindings()
        android = self.libraries.file(ANDROID_TO_COMPILE)
        path = ":".join([*(x["jar"] for x in libraries), str(android)])
        java = [*(self.made / "r").rglob("*.java"), *(self.made / "bindings").rglob("*.java")]
        self._kotlin(path, self.made / "classes", [*sorted((APP / "src/main/java").rglob("*.kt")), *java])
        run(
            "javac",
            "-nowarn",
            "-d",
            self.made / "classes",
            "-cp",
            f"{self.made / 'classes'}:{path}",
            *java,
            stderr=subprocess.DEVNULL,
        )
        tests = ":".join(self._list("tests"))
        base = APP / "src/test/java" / PACKAGE.replace(".", "/") / "ScreenTest.kt"
        self._kotlin(
            f"{self.made / 'classes'}:{tests}:{path}",
            self.made / "scenes",
            [base, *sorted((HERE / "scenes").glob("*.kt"))],
            f"-Xfriend-paths={self.made / 'classes'}",
        )
        home = Path(
            run("java", "-XshowSettings:properties", "-version", capture_output=True, text=True)
            .stderr.split("java.home = ")[1]
            .split("\n")[0]
        )
        run(
            "cc",
            "-O2",
            "-shared",
            "-fPIC",
            f"-I{home}/include",
            f"-I{home}/include/linux",
            HERE / "gl.c",
            "-o",
            self.made / "libstudiogl.so",
            "-lEGL",
            "-lGLESv2",
        )
        print("studio: the app and the scenes are compiled")

    def _kotlin(self, path: str, to: Path, files: list, *more: str):
        said = self.made / f"{to.name}.args"
        said.write_text(
            "\n".join(
                ["-jvm-target", "17", "-nowarn", "-no-stdlib", "-no-reflect", *more, "-cp", path, "-d", str(to), *map(str, files)]
            )
        )
        done = subprocess.run(
            ["java", "-Xmx3g", "-cp", ":".join(self._list("kotlin")), "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler", f"@{said}"]
        )
        if done.returncode:
            raise SystemExit(f"studio: {to.name} could not be compiled")

    def _resources(self, libraries: list):
        """The resources as one file and the classes R, as the Android plugin makes them."""
        aapt2, flat = self.cache / "aapt2", self.cache / "flat"
        flat.mkdir(exist_ok=True)
        (self.made / "r").mkdir(parents=True)
        (self.made / "assets").mkdir()
        parts = []
        for x in libraries:
            if x.get("res"):
                part = flat / (Path(x["res"]).parent.name + ".zip")
                if not part.exists():
                    run(aapt2, "compile", "--legacy", "--dir", x["res"], "-o", part)
                parts.append(part)
        parts.append(self._build_strings(flat))
        parts.append(self.made / "app.zip")
        run(aapt2, "compile", "--legacy", "--dir", APP / "src/main/res", "-o", parts[-1])
        manifest = self.made / "AndroidManifest.xml"
        manifest.write_text(self._manifest(), encoding="utf-8")
        packages = sorted({x["package"] for x in libraries if "package" in x})
        run(
            aapt2,
            "link",
            "-o",
            self.made / "resources.ap_",
            "-I",
            self.libraries.file(ANDROID_TO_COMPILE),
            "--manifest",
            manifest,
            "--java",
            self.made / "r",
            "--auto-add-overlay",
            "--no-version-vectors",
            "--extra-packages",
            ":".join(packages),
            *(a for p in parts for a in ("-R", p)),
        )
        config = self.made / "config/com/android/tools/test_config.properties"
        config.parent.mkdir(parents=True)
        config.write_text(
            f"android_custom_package={PACKAGE}\nandroid_merged_assets={self.made}/assets\nandroid_merged_manifest={manifest}\nandroid_resource_apk={self.made}/resources.ap_\n"
        )

    def _build_strings(self, flat: Path) -> Path:
        """The strings that Gradle writes: which build this is. The pictures show a release."""
        folder = self.made / "said/values"
        folder.mkdir(parents=True)
        version = re.search(r'versionName = "([^"]+)"', (APP / "build.gradle.kts").read_text(encoding="utf-8")).group(1)
        (folder / "build.xml").write_text(
            '<?xml version="1.0" encoding="utf-8"?>\n<resources>'
            f'<string name="build_git" translatable="false">v{version}-0-g0000000</string>'
            f'<string name="build_date" translatable="false">{datetime.date.today()}</string></resources>\n'
        )
        run(self.cache / "aapt2", "compile", "--legacy", "--dir", folder.parent, "-o", flat / "said.zip")
        return flat / "said.zip"

    def _manifest(self) -> str:
        """The manifest of the app with what the Android plugin adds to it."""
        gradle = (APP / "build.gradle.kts").read_text(encoding="utf-8")
        said = lambda name: re.search(name + r' = "?([^"\n]+)', gradle).group(1)
        text = (APP / "src/main/AndroidManifest.xml").read_text(encoding="utf-8").replace("${applicationId}", PACKAGE)
        head = f' package="{PACKAGE}" android:versionCode="{said("versionCode")}" android:versionName="{said("versionName")}">'
        text = re.sub(
            r"(<manifest\b[^>]*)>",
            lambda m: m.group(1)
            + head
            + f'<uses-sdk android:minSdkVersion="{said("minSdk")}" android:targetSdkVersion="{said("targetSdk")}"/>',
            text,
            count=1,
        )
        started = (
            "androidx.emoji2.text.EmojiCompatInitializer",
            "androidx.lifecycle.ProcessLifecycleInitializer",
            "androidx.profileinstaller.ProfileInstallerInitializer",
        )
        provider = f'<provider android:name="androidx.startup.InitializationProvider" android:authorities="{PACKAGE}.androidx-startup" android:exported="false">'
        provider += "".join(f'<meta-data android:name="{s}" android:value="androidx.startup"/>' for s in started) + "</provider>"
        text = text.replace(
            "<application", '<application android:appComponentFactory="androidx.core.app.CoreComponentFactory"', 1
        )
        return text.replace("</application>", provider + "</application>")

    def _bindings(self):
        """The classes of the view binding, one for each layout."""
        android = "{http://schemas.android.com/apk/res/android}"
        known = {
            "View": "android.view.View",
            "ViewStub": "android.view.ViewStub",
            "SurfaceView": "android.view.SurfaceView",
            "TextureView": "android.view.TextureView",
        }
        kind = lambda tag: tag if "." in tag else known.get(tag, "android.widget." + tag)
        folder = self.made / "bindings" / PACKAGE.replace(".", "/") / "databinding"
        folder.mkdir(parents=True)
        for file in (APP / "src/main/res/layout").glob("*.xml"):
            root = ET.parse(file).getroot()
            views = []
            for e in root.iter():
                if e is root or not isinstance(e.tag, str) or not e.get(android + "id"):
                    continue
                name = e.get(android + "id").split("/")[1]
                first, *rest = name.split("_")
                views.append((first + "".join(p[:1].upper() + p[1:] for p in rest), kind(e.tag), name))
            cls = "".join(p.capitalize() for p in file.stem.split("_")) + "Binding"
            top = kind(root.tag)
            fields = "".join(f"  public final {t} {f};\n" for f, t, _ in views)
            finds = "".join(f"    {f} = ({t}) v.findViewById(R.id.{i});\n" for f, t, i in views)
            (folder / f"{cls}.java").write_text(
                f"package {PACKAGE}.databinding;\nimport android.view.*;\nimport {PACKAGE}.R;\nimport androidx.annotation.NonNull;\n"
                f"public final class {cls} {{\n  private final {top} root;\n{fields}  private {cls}({top} v) {{\n    root = v;\n{finds}  }}\n"
                f"  @NonNull public {top} getRoot() {{ return root; }}\n"
                f"  @NonNull public static {cls} inflate(@NonNull LayoutInflater i) {{ return inflate(i, null, false); }}\n"
                f"  @NonNull public static {cls} inflate(@NonNull LayoutInflater i, ViewGroup p, boolean attach) {{\n"
                f"    View v = i.inflate(R.layout.{file.stem}, p, false);\n    if (attach) p.addView(v);\n    return bind(v);\n  }}\n"
                f"  @NonNull public static {cls} bind(@NonNull View v) {{ return new {cls}(({top}) v); }}\n}}\n",
                encoding="utf-8",
            )

    # ---- filming

    def film(self, lang: str, scenes: str, names: list):
        """Plays the scenes of a class of `scenes/` in one language."""
        if not (self.demo / lang).is_dir():
            raise SystemExit(f"studio: no demo files in {self.demo}; README.md tells where they are")
        android = self.made / "android"
        if not android.is_dir():
            android.mkdir()
            jar = self.libraries.file(ANDROID_TO_RUN)
            os.link(jar, android / jar.name.replace("org.robolectric__", "").replace("__", "-"))
        path = [
            self.made / "config",
            self.made / "scenes",
            self.made / "classes",
            *self._list("tests"),
            *(x["jar"] for x in self._list("app")),
            self.libraries.file(ANDROID_TO_COMPILE),
        ]
        said = {
            "robolectric.offline": "true",
            "robolectric.dependency.dir": android,
            "java.library.path": self.core,
            "hostCoreDir": self.core,
            "studio.gl": self.made / "libstudiogl.so",
            "studio.demo": self.demo,
            "studio.out": self.films,
            "studio.lang": lang,
            "studio.scenes": " ".join(names),
        }
        done = subprocess.run(
            [
                "java",
                "-Xmx3g",
                "--add-opens=java.base/java.lang=ALL-UNNAMED",
                "--add-opens=java.base/java.io=ALL-UNNAMED",
                "-Dfile.encoding=UTF-8",
                "-Dstdout.encoding=UTF-8",
                *(f"-D{k}={v}" for k, v in said.items()),
                "-cp",
                ":".join(map(str, path)),
                "org.junit.runner.JUnitCore",
                f"{PACKAGE}.{scenes}",
            ],
            cwd=APP,
            env={**os.environ, "CI": "true", "EGL_PLATFORM": "surfaceless", "LIBGL_ALWAYS_SOFTWARE": "1"},
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        (self.films / f"{scenes}-{lang}.log").write_text(done.stdout, encoding="utf-8")
        if done.returncode or "BROKEN" in done.stdout:
            print(
                "\n".join(l for l in done.stdout.splitlines() if "BROKEN" in l or "Error" in l or l.startswith("   at "))[:4000]
            )
            raise SystemExit(
                f"studio: a scene did not go as written; the whole of it is in {self.films / f'{scenes}-{lang}.log'}"
            )

    def pictures(self, lang: str, names: list):
        """Films the pictures of the guide."""
        shutil.rmtree(self.films / lang / "stills", ignore_errors=True)
        self.film(lang, "Guide", names)
        self.keep_pictures(lang)

    def keep_pictures(self, lang: str):
        """Puts the filmed pictures, smaller, where build.py takes them from."""
        from PIL import Image

        to = HERE.parent / "pictures" / lang
        to.mkdir(parents=True, exist_ok=True)
        file = to / "marks.json"
        marks = json.loads(file.read_text(encoding="utf-8")) if file.is_file() else {}
        used = {"section", *re.findall(r'^name = "(\w+)"', (HERE.parent / "texts.toml").read_text(encoding="utf-8"), re.M)}
        for about in sorted((self.films / lang / "stills").glob("*.json")):
            if about.stem not in used:
                continue
            place = json.loads(about.read_text(encoding="utf-8"))
            marks[about.stem] = {"size": [place["w"], place["h"]], "marks": [[round(v) for v in m] for m in place["marks"]]}
            with Image.open(about.with_suffix(".png")) as im:
                small = im.convert("RGB").resize((1440, round(im.height * 1440 / im.width)), Image.Resampling.LANCZOS)
            part = self.films / "part.avif"
            small.save(part, quality=55, speed=4, subsampling="4:4:4")
            shutil.move(part, to / f"{about.stem}.avif")
        rows = ",\n".join(f"{json.dumps(k)}: {json.dumps(marks[k])}" for k in sorted(marks))
        file.write_text("{\n" + rows + "\n}\n", encoding="utf-8")
        print(f"studio: {len(marks)} pictures in {to}")
        shots = ROOT / "fastlane/metadata/android" / STORE[lang] / "images/phoneScreenshots"
        shutil.rmtree(shots, ignore_errors=True)
        shots.mkdir(parents=True)
        for n, name in enumerate(SCREENSHOTS, 1):
            with Image.open(to / f"{name}.avif") as im:
                im.convert("RGB").resize((1280, 800), Image.Resampling.LANCZOS).save(shots / f"{n}.jpg", quality=80, optimize=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    ap.add_argument("what", choices=["setup", "app", "pictures", "clips", "hero"])
    ap.add_argument("language", nargs="?", choices=LANGUAGES)
    ap.add_argument("names", nargs="*", help="only these pictures or clips")
    ap.add_argument(
        "--cache",
        type=Path,
        default=Path.home() / ".cache/sikkatucad-studio",
        help="the folder of the libraries, of the compiled app and of the films",
    )
    ap.add_argument("--demo", type=Path, default=Path.home() / "sikkatucad-demo", help="the folder of the demo files")
    args = ap.parse_args()
    studio = Studio(args.cache.resolve(), args.demo.resolve())
    if args.what in ("setup", "app"):
        getattr(studio, args.what)()
        return
    if not args.language:
        ap.error("name a language: " + ", ".join(LANGUAGES))
    if args.what == "pictures":
        studio.pictures(args.language, args.names)
        return
    import clips  # needs OpenCV and cairo, the rest does not

    clips.make(studio, args.what, args.language, args.names)


if __name__ == "__main__":
    sys.exit(main())
