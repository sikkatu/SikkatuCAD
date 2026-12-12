# ci-evidence

Results of the GitHub Actions runs of this repository, written by `.github/ci-evidence.sh` at
the end of each run; nothing here is edited by hand or merged into main. `INDEX.md` lists the
latest run of each workflow on each branch. `<workflow>/<branch>/` holds `SUMMARY.md`, `logs/`
and `files/` of that run; `git log -- <workflow>/<branch>` gives the earlier runs.

    git fetch origin ci-evidence
    git show FETCH_HEAD:INDEX.md
