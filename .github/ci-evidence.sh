#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The results of this workflow run on the branch ci-evidence, which anyone can read with git,
# without a GitHub login:
#
#   git fetch origin ci-evidence && git show FETCH_HEAD:INDEX.md
#
# One folder per workflow and branch (pr-N for a pull request): SUMMARY.md with every job, its
# result and its failed steps; logs/<job>.log with the end of the log of every finished job
# (timestamps and colours removed); files/ with the files and folders given as arguments. Each
# run replaces its folder, the history of the branch keeps the earlier runs, and INDEX.md lists
# the latest run in every folder. The branch shares no history with main and is never merged.
#
# Runs as the last job of a workflow (needs: all other jobs, if: !cancelled()) with the
# permissions contents: write and actions: read and GH_TOKEN set to the job's token. Pushes made
# with that token start no workflow runs. No Python.
#
#   bash .github/ci-evidence.sh [file or folder...]
set -euo pipefail

branch=ci-evidence
repo=${GITHUB_REPOSITORY:?}
run=${GITHUB_RUN_ID:?}
attempt=${GITHUB_RUN_ATTEMPT:-1}
token=${GH_TOKEN:?}
self=${EVIDENCE_JOB:-${GITHUB_JOB:-evidence}}
lines=${EVIDENCE_LOG_LINES:-3000}
max_file_kb=${EVIDENCE_MAX_FILE_KB:-4096}
remote=${EVIDENCE_REMOTE:-https://github.com/$repo.git}
tmp=$(mktemp -d "${RUNNER_TEMP:-/tmp}/ci-evidence.XXXXXX")

slug() { tr '[:upper:]' '[:lower:]' | sed -E 's/[^a-z0-9._]+/-/g; s/^-+//; s/-+$//'; }
api() { gh api -H 'Accept: application/vnd.github+json' "$@"; }

workflow=${GITHUB_WORKFLOW:-workflow}
if [ "${GITHUB_EVENT_NAME:-}" = pull_request ]; then
  ref="pr-$(jq -r .pull_request.number "$GITHUB_EVENT_PATH")"
  sha=$(jq -r .pull_request.head.sha "$GITHUB_EVENT_PATH")
else
  ref=$(printf '%s' "${GITHUB_REF_NAME:-unknown}" | slug)
  sha=${GITHUB_SHA:?}
fi
dir="$(printf '%s' "$workflow" | slug)/$ref"
out="$tmp/stage/$dir"
mkdir -p "$out/logs"

run_json=$(api "repos/$repo/actions/runs/$run")
title=$(jq -r '.display_title // ""' <<<"$run_json" | head -1)
url=$(jq -r .html_url <<<"$run_json")
jobs=$(api --paginate "repos/$repo/actions/runs/$run/attempts/$attempt/jobs?per_page=100" --jq '.jobs[]' |
  jq -s --arg self "$self" '[.[] | select(.name != $self)]')
result=$(jq -r '
  if any(.[]; .conclusion == "failure" or .conclusion == "timed_out") then "failure"
  elif any(.[]; .conclusion == "cancelled") then "cancelled"
  elif all(.[]; .conclusion == "success" or .conclusion == "skipped" or .conclusion == "neutral")
  then "success"
  else "incomplete" end' <<<"$jobs")
now=$(date -u +%Y-%m-%dT%H:%M:%SZ)

{
  echo "# $workflow on $ref: $result"
  echo
  echo "- commit: \`$sha\` $title"
  echo "- run: $url (attempt $attempt, event ${GITHUB_EVENT_NAME:-?})"
  echo "- written: $now"
  echo
  echo "| Job | Result | Minutes | Failed steps |"
  echo "| --- | --- | --- | --- |"
  jq -r '.[] | [
      .name,
      (.conclusion // .status),
      (if .started_at and .completed_at then
         (((.completed_at | fromdateiso8601) - (.started_at | fromdateiso8601)) / 6 | round / 10
          | tostring)
       else "" end),
      ([.steps[]? | select(.conclusion == "failure") | "\(.number). \(.name)"] | join("; "))
    ] | "| " + (map(gsub("\\|"; "\\|")) | join(" | ")) + " |"' <<<"$jobs"
  echo
  echo "Logs: \`logs/<job>.log\`, the last $lines lines of each finished job."
} > "$out/SUMMARY.md"

# The log of a job is there once the job is finished; it can take a few seconds more.
jq -r '.[] | select(.status == "completed" and .conclusion != "skipped") | "\(.id)\t\(.name)"' \
  <<<"$jobs" > "$tmp/jobs.tsv"
while IFS=$'\t' read -r id name; do
  f="$out/logs/$(printf '%s' "$name" | slug).log"
  got=""
  # curl, not gh api: gh refuses to print a log with terminal escape sequences (every job log
  # has colours). The API answers with a redirect to a signed address; curl does not send the
  # token on to that other host.
  for i in 1 2 3 4 5 6; do
    if curl -fsSL -H "Authorization: Bearer $token" -H 'Accept: application/vnd.github+json' \
      -o "$tmp/raw" "${GITHUB_API_URL:-https://api.github.com}/repos/$repo/actions/jobs/$id/logs" \
      2> "$tmp/err"; then got=1; break; fi
    sleep $((i * 5))
  done
  if [ -z "$got" ]; then
    echo "(no log: $(tail -1 "$tmp/err"))" > "$f"
    continue
  fi
  sed -E 's/^\xEF\xBB\xBF//; s/^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z ?//; s/\x1B\[[0-9;]*[A-Za-z]//g' \
    "$tmp/raw" > "$tmp/clean"
  total=$(wc -l < "$tmp/clean")
  {
    if [ "$total" -gt "$lines" ]; then echo "(job $name: the last $lines of $total lines)"; fi
    tail -n "$lines" "$tmp/clean"
  } > "$f"
done < "$tmp/jobs.tsv"

if [ "$#" -gt 0 ]; then
  mkdir -p "$out/files"
  {
    echo
    echo "## Files"
    echo
    for p in "$@"; do
      if [ -e "$p" ]; then cp -r -- "$p" "$out/files/"; else echo "- not found: \`$p\`"; fi
    done
    find "$out/files" -type f -size +"${max_file_kb}"k -print0 | while IFS= read -r -d '' big; do
      echo "- left out (over $max_file_kb KiB): \`${big#"$out/"}\`"
      rm -f -- "$big"
    done
    (cd "$out" && find files -type f | sort | sed 's/.*/- [&](&)/')
  } >> "$out/SUMMARY.md"
fi
printf '%s\t%s\t%s\t%s\t%s\n' "$workflow" "$result" "$sha" "$url" "$now" > "$out/meta.tsv"

readme() {
  cat <<'EOF'
# ci-evidence

Results of the GitHub Actions runs of this repository, written by `.github/ci-evidence.sh` at
the end of each run; nothing here is edited by hand or merged into main. `INDEX.md` lists the
latest run of each workflow on each branch. `<workflow>/<branch>/` holds `SUMMARY.md`, `logs/`
and `files/` of that run; `git log -- <workflow>/<branch>` gives the earlier runs.

    git fetch origin ci-evidence
    git show FETCH_HEAD:INDEX.md
EOF
}

index() {
  echo "# Latest runs"
  echo
  echo "| Folder | Workflow | Result | Commit | Written |"
  echo "| --- | --- | --- | --- | --- |"
  for m in */*/meta.tsv; do
    [ -f "$m" ] || continue
    IFS=$'\t' read -r w res s _ t < "$m"
    echo "| [${m%/meta.tsv}](${m%/meta.tsv}/SUMMARY.md) | $w | $res | \`${s:0:7}\` | $t |"
  done
}

# Every attempt starts from the branch as it is now and only replaces this run's folder, so two
# workflows finishing at the same time cannot conflict; the later push simply retries.
publish() {
  local work="$tmp/work" rc
  rm -rf "$work"
  git -c init.defaultBranch="$branch" init -q "$work" || return 1
  cd "$work" || return 1
  git config user.name 'sikkatu'
  git config user.email 'sikkatu@users.noreply.github.com'
  git config http.https://github.com/.extraheader \
    "AUTHORIZATION: basic $(printf 'x-access-token:%s' "$token" | base64 -w0)"
  git remote add origin "$remote"
  if git ls-remote --exit-code --heads origin "$branch" > /dev/null; then
    git fetch -q --depth=1 origin "$branch" || return 1
    git checkout -q -B "$branch" FETCH_HEAD || return 1
  else
    rc=$?
    [ "$rc" -eq 2 ] || return 1
    readme > README.md
  fi
  rm -rf "$dir" && mkdir -p "$(dirname "$dir")" && cp -r "$out" "$dir" || return 1
  index > INDEX.md || return 1
  git add -A || return 1
  git commit -q -m "$workflow on $ref: $result (${sha:0:7}, run $run)" || return 1
  git push -q origin "HEAD:refs/heads/$branch"
}

for i in 1 2 3 4 5 6; do
  if (publish); then
    echo "$dir on $branch: $result"
    exit 0
  fi
  sleep $((i * 5))
done
echo "::error::could not push to the branch $branch" >&2
exit 1
