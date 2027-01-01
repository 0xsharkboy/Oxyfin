#!/usr/bin/env bash
# Starts or stops a disposable Jellyfin server with a demo library, for screenshots.
# Usage: jellyfin-demo-server.sh up [TAG] | down
# `up` prints `export` lines on stdout; progress goes to stderr. It downloads
# metadata and artwork from Jellyfin's online providers (TMDb). The media files
# are tiny placeholders as long as the real titles.
# OXYFIN_DEMO_SCAN_TIMEOUT sets the metadata wait in seconds (default 900).
set -euo pipefail

if [ "${1:-}" = up ] && ! command -v ffmpeg >/dev/null 2>&1; then
  if [ -z "${OXYFIN_DEMO_IN_NIX:-}" ] && command -v nix >/dev/null 2>&1; then
    echo "ffmpeg not found, re-running under nix develop" >&2
    export OXYFIN_DEMO_IN_NIX=1
    self=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")
    exec nix develop --quiet "$(dirname "$(dirname "$self")")" -c "$self" "$@"
  fi
  echo "ffmpeg not found: install it or run inside nix develop" >&2
  exit 1
fi

NAME=oxyfin-demo-jellyfin
PORT=${OXYFIN_DEMO_PORT:-18097}
BASE=http://127.0.0.1:$PORT
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
MEDIA=$ROOT/target/jellyfin-demo-media
USER_NAME=demo
PASSWORD=demo
JSON='Content-Type: application/json'
ACCEPT='Accept: application/json'
AUTH='Authorization: MediaBrowser Client="Oxyfin Demo", Device="demo", DeviceId="oxyfin-demo", Version="0.0.0"'

# Folder name (with the provider id Jellyfin matches on) and runtime in minutes.
MOVIES=(
  "Dune (2021) [imdbid-tt1160419]|155"
  "Dune Part Two (2024) [imdbid-tt15239678]|166"
  "Blade Runner 2049 (2017) [imdbid-tt1856101]|164"
  "Arrival (2016) [imdbid-tt2543164]|116"
  "Interstellar (2014) [imdbid-tt0816692]|169"
  "Mad Max Fury Road (2015) [imdbid-tt1392190]|120"
  "Spider-Man Into the Spider-Verse (2018) [imdbid-tt4633694]|117"
  "La La Land (2016) [imdbid-tt3783958]|128"
  "Everything Everywhere All at Once (2022) [imdbid-tt6710474]|139"
  "Spirited Away (2001) [imdbid-tt0245429]|125"
  "Spider-Man Across the Spider-Verse (2023) [imdbid-tt9362722]|140"
  "Oppenheimer (2023) [imdbid-tt15398776]|180"
  "Top Gun Maverick (2022) [imdbid-tt1745960]|131"
  "The Batman (2022) [imdbid-tt1877830]|176"
  "Inception (2010) [imdbid-tt1375666]|148"
  "Parasite (2019) [imdbid-tt6751668]|132"
  "The Grand Budapest Hotel (2014) [imdbid-tt2278388]|99"
  "Knives Out (2019) [imdbid-tt8946378]|130"
  "Coco (2017) [imdbid-tt2380307]|105"
  "Your Name. (2016) [imdbid-tt5311514]|106"
)
# Show folder, episode file stem and runtime in minutes.
EPISODES=(
  "Severance (2022) [tmdbid-95396]|Season 01/Severance S01E01|57"
  "Severance (2022) [tmdbid-95396]|Season 01/Severance S01E02|53"
  "Severance (2022) [tmdbid-95396]|Season 01/Severance S01E03|56"
  "Severance (2022) [tmdbid-95396]|Season 02/Severance S02E01|52"
  "Severance (2022) [tmdbid-95396]|Season 02/Severance S02E02|49"
  "Arcane (2021) [tmdbid-94605]|Season 01/Arcane S01E01|43"
  "Arcane (2021) [tmdbid-94605]|Season 01/Arcane S01E02|40"
  "Arcane (2021) [tmdbid-94605]|Season 01/Arcane S01E03|41"
  "The Last of Us (2023) [tmdbid-100088]|Season 01/The Last of Us S01E01|81"
  "The Last of Us (2023) [tmdbid-100088]|Season 01/The Last of Us S01E02|53"
  "The Last of Us (2023) [tmdbid-100088]|Season 01/The Last of Us S01E03|76"
)
PLAYER_ITEM="Dune Part Two (2024) [imdbid-tt15239678]"
EXPECTED=$((${#MOVIES[@]} + ${#EPISODES[@]}))

log() { echo "$*" >&2; }

ffm() { env -u LD_LIBRARY_PATH ffmpeg -v error -y -threads 4 "$@"; }

# One frame per second at a tiny bitrate keeps a two-hour file small.
placeholder() {
  local out=$1 minutes=$2 seconds=$(($2 * 60))
  ffm -f lavfi -i "color=c=0x101418:s=320x180:r=1:d=$seconds" \
    -f lavfi -i "anullsrc=r=8000:cl=mono" -t "$seconds" \
    -c:v libx264 -preset ultrafast -tune stillimage -crf 45 -g 600 -pix_fmt yuv420p \
    -c:a aac -b:a 8k -metadata:s:a:0 language=eng "$out"
  [ -s "$out" ] || { log "could not write $out ($minutes min)"; return 1; }
}

gen_media() {
  rm -rf "$MEDIA"
  local entry folder minutes show stem
  for entry in "${MOVIES[@]}"; do
    IFS='|' read -r folder minutes <<<"$entry"
    mkdir -p "$MEDIA/movies/$folder"
    placeholder "$MEDIA/movies/$folder/$folder.mkv" "$minutes"
  done
  for entry in "${EPISODES[@]}"; do
    IFS='|' read -r show stem minutes <<<"$entry"
    mkdir -p "$(dirname "$MEDIA/shows/$show/$stem")"
    placeholder "$MEDIA/shows/$show/$stem.mkv" "$minutes"
  done
}

# Rebuilds the player item from its backdrop, with two audio languages and subtitles.
# The picture has the ratio of a 1272x812 window, so that the player shows no black bars.
rebuild_player_item() {
  local backdrop=$1 folder=$PLAYER_ITEM minutes entry dir
  for entry in "${MOVIES[@]}"; do
    [ "${entry%%|*}" = "$folder" ] && minutes=${entry##*|}
  done
  dir=$MEDIA/movies/$folder
  printf '%s\n' 1 '00:00:02,000 --> 00:00:06,000' '[wind over the dunes]' '' \
    2 '00:00:20,000 --> 00:00:24,000' '[distant drums]' >"$dir/subs.srt"
  local seconds=$((minutes * 60))
  ffm -loop 1 -framerate 1 -i "$backdrop" -f lavfi -i "anullsrc=r=16000:cl=stereo" \
    -f lavfi -i "anullsrc=r=16000:cl=stereo" -i "$dir/subs.srt" -t "$seconds" \
    -map 0:v -map 1:a -map 2:a -map 3:s \
    -vf "scale=1920:1226:force_original_aspect_ratio=increase,crop=1920:1226,format=yuv420p" \
    -c:v libx264 -preset ultrafast -tune stillimage -crf 30 -g 600 -r 1 \
    -c:a aac -b:a 16k -c:s srt \
    -metadata:s:a:0 language=eng -metadata:s:a:1 language=fre -metadata:s:s:0 language=eng \
    "$dir/next.mkv"
  rm -f "$dir/subs.srt"
  mv "$dir/next.mkv" "$dir/$folder.mkv"
}

# The server answers 503 for a few seconds while it starts up.
retry() {
  local deadline=$((SECONDS + 120)) code
  while :; do
    code=$(curl -s -o /dev/null -w '%{http_code}' "$@" || true)
    case $code in 2*) return 0 ;; esac
    if ((SECONDS >= deadline)); then
      log "timeout (HTTP $code): $*"
      return 1
    fi
    sleep 1
  done
}

wait_public_info() {
  local deadline=$((SECONDS + 120))
  until curl -sf -H "$ACCEPT" "$BASE/System/Info/Public" | jq -e . >/dev/null 2>&1; do
    if ((SECONDS >= deadline)); then
      log "server did not start within 120 s"
      return 1
    fi
    sleep 1
  done
}

run_wizard() {
  retry -X POST -H "$JSON" "$BASE/Startup/Configuration" \
    -d '{"UICulture":"en-US","MetadataCountryCode":"US","PreferredMetadataLanguage":"en"}'
  retry "$BASE/Startup/User"
  retry -X POST -H "$JSON" "$BASE/Startup/User" -d "{\"Name\":\"$USER_NAME\",\"Password\":\"$PASSWORD\"}"
  retry -X POST -H "$JSON" "$BASE/Startup/RemoteAccess" -d '{"EnableRemoteAccess":true}'
  retry -X POST "$BASE/Startup/Complete"
  local completed
  completed=$(curl -sf -H "$ACCEPT" "$BASE/System/Info/Public" | jq -r .StartupWizardCompleted)
  if [ "$completed" != true ]; then
    log "startup wizard did not complete"
    return 1
  fi
}

api() {
  local method=$1 path=$2
  shift 2
  curl -sf -X "$method" -H "$ACCEPT" -H "$AUTH, Token=\"$TOKEN\"" "$@" "$BASE$path"
}

add_library() {
  local name=$1 type=$2 path=$3 options
  options=$(jq -nc --arg path "$path" \
    '{LibraryOptions: {PathInfos: [{Path: $path}], EnableInternetProviders: true,
      PreferredMetadataLanguage: "en", MetadataCountryCode: "US",
      EnableTrickplayImageExtraction: false, EnableChapterImageExtraction: false}}')
  api POST "/Library/VirtualFolders?name=$name&collectionType=$type&refreshLibrary=false" \
    -H "$JSON" -d "$options" >/dev/null
}

# Counts the videos the scan found and those whose provider match gave a backdrop.
scan_state() {
  api GET "/Items?recursive=true&includeItemTypes=Movie,Series&fields=ProviderIds" |
    jq -r '[.Items[] | select((.BackdropImageTags | length) > 0)] | length' || echo 0
}

wait_scan() {
  local timeout=${OXYFIN_DEMO_SCAN_TIMEOUT:-900} start=$SECONDS count=0 art=0 shows=3
  local deadline=$((SECONDS + timeout)) next_log=$((SECONDS + 15))
  while ((SECONDS < deadline)); do
    count=$(api GET "/Items?recursive=true&includeItemTypes=Movie,Episode" | jq -r .TotalRecordCount || echo 0)
    art=$(scan_state)
    if [ "$count" = "$EXPECTED" ] && [ "$art" = $((${#MOVIES[@]} + shows)) ] &&
      [ "$(api GET /Library/VirtualFolders | jq '[.[] | select(.RefreshStatus == "Active")] | length')" = 0 ]; then
      return 0
    fi
    if ((SECONDS >= next_log)); then
      log "  scan in progress: $count/$EXPECTED videos, $art with artwork after $((SECONDS - start)) s"
      next_log=$((SECONDS + 15))
    fi
    sleep 3
  done
  log "scan incomplete after ${timeout} s: $count/$EXPECTED videos, $art with artwork"
  return 1
}

item_id() {
  local type=$1 term=$2
  api GET "/Items?recursive=true&includeItemTypes=$type&searchTerm=$(jq -rn --arg t "$term" '$t | @uri')" |
    jq -r --arg t "$term" '[.Items[] | select(.Name == $t)][0].Id // empty'
}

episode_id() {
  local series=$1 season=$2 episode=$3 sid
  sid=$(item_id Series "$series")
  api GET "/Shows/$sid/Episodes?season=$season&userId=$USER_ID" |
    jq -r --argjson e "$episode" '.Items[] | select(.IndexNumber == $e) | .Id'
}

# Marks an item as partly played at the given share of its runtime.
resume_at() {
  local id=$1 percent=$2 minutes_ago=$3 ticks when
  ticks=$(api GET "/Items/$id?userId=$USER_ID" | jq -r --argjson p "$percent" '(.RunTimeTicks * $p / 100) | floor')
  when=$(date -u -d "-$minutes_ago minutes" +%Y-%m-%dT%H:%M:%S.0000000Z)
  api POST "/UserItems/$id/UserData?userId=$USER_ID" -H "$JSON" \
    -d "{\"PlaybackPositionTicks\":$ticks,\"LastPlayedDate\":\"$when\"}" >/dev/null
}

watched() { api POST "/UserPlayedItems/$1?userId=$USER_ID" >/dev/null; }
favorite() { api POST "/UserFavoriteItems/$1?userId=$USER_ID" >/dev/null; }

set_user_state() {
  local dune2 br arcane3 sev2
  dune2=$(item_id Movie "Dune: Part Two")
  br=$(item_id Movie "Blade Runner 2049")
  sev2=$(episode_id Severance 1 2)
  arcane3=$(episode_id Arcane 1 3)
  for id in "$dune2" "$br" "$sev2" "$arcane3"; do
    [ -n "$id" ] || { log "an item for the watch state is missing"; return 1; }
  done
  watched "$(item_id Movie "Dune")"
  watched "$(item_id Movie "Arrival")"
  watched "$(item_id Movie "Inception")"
  watched "$(episode_id Severance 1 1)"
  watched "$(episode_id Arcane 1 1)"
  watched "$(episode_id Arcane 1 2)"
  watched "$(episode_id "The Last of Us" 1 1)"
  resume_at "$dune2" 38 30
  resume_at "$sev2" 62 600
  resume_at "$arcane3" 24 1500
  resume_at "$br" 71 3000
  favorite "$(item_id Movie "Interstellar")"
  favorite "$(item_id Movie "Spirited Away")"
  favorite "$(item_id Movie "Parasite")"
  favorite "$(item_id Series "Severance")"
}

create_collection() {
  local name=$1 ids=$2
  api POST "/Collections?name=$(jq -rn --arg t "$name" '$t | @uri')&ids=$ids" >/dev/null
}

up() {
  local tag=${1:-12.4}
  if [[ ! ${OXYFIN_DEMO_SCAN_TIMEOUT:-900} =~ ^[0-9]+$ ]]; then
    log "OXYFIN_DEMO_SCAN_TIMEOUT must be a number of seconds, got: $OXYFIN_DEMO_SCAN_TIMEOUT"
    return 2
  fi
  down_quiet
  trap cleanup_on_failure EXIT
  log "generating placeholder media in $MEDIA"
  gen_media
  log "starting jellyfin/jellyfin:$tag"
  docker run -d --rm --name "$NAME" -p "127.0.0.1:$PORT:8096" \
    -v "$MEDIA:/media:ro" "jellyfin/jellyfin:$tag" >/dev/null
  log "waiting for the server"
  wait_public_info
  log "running the startup wizard"
  run_wizard

  local login
  login=$(curl -sf -X POST -H "$JSON" -H "$ACCEPT" -H "$AUTH" \
    "$BASE/Users/AuthenticateByName" -d "{\"Username\":\"$USER_NAME\",\"Pw\":\"$PASSWORD\"}")
  TOKEN=$(jq -r .AccessToken <<<"$login")
  USER_ID=$(jq -r .User.Id <<<"$login")

  log "naming the server"
  api GET /System/Configuration |
    jq -c '.ServerName = "Oxyfin Demo" | .MinResumeDurationSeconds = 0' |
    api POST /System/Configuration -H "$JSON" --data-binary @- >/dev/null

  log "creating libraries"
  add_library Movies movies /media/movies
  add_library Shows tvshows /media/shows
  # A refresh asked while another library scans is dropped, so scan once after both exist.
  api POST /Library/Refresh >/dev/null
  log "waiting for the scan and the metadata download"
  wait_scan

  log "rebuilding the player item from its backdrop"
  local dune2 backdrop
  dune2=$(item_id Movie "Dune: Part Two")
  backdrop=$(mktemp --suffix=.jpg)
  api GET "/Items/$dune2/Images/Backdrop/0?maxWidth=2180&quality=95" -o "$backdrop"
  rebuild_player_item "$backdrop"
  rm -f "$backdrop"
  api POST "/Items/$dune2/Refresh?metadataRefreshMode=FullRefresh&imageRefreshMode=Default&replaceAllMetadata=false&replaceAllImages=false" >/dev/null
  local deadline=$((SECONDS + 120))
  until api GET "/Items/$dune2?userId=$USER_ID&fields=MediaStreams" |
    jq -e '[.MediaStreams[] | select(.Type == "Audio")] | length == 2' >/dev/null; do
    if ((SECONDS >= deadline)); then
      log "the player item was not probed again"
      return 1
    fi
    sleep 2
  done

  log "creating collections"
  create_collection "Dune Collection" "$(item_id Movie "Dune"),$dune2"
  create_collection "Spider-Man: Spider-Verse Collection" \
    "$(item_id Movie "Spider-Man: Into the Spider-Verse"),$(item_id Movie "Spider-Man: Across the Spider-Verse")"

  log "setting the watch state"
  set_user_state

  echo "export OXYFIN_DEMO_SERVER=$BASE"
  echo "export OXYFIN_DEMO_USER=$USER_NAME"
  echo "export OXYFIN_DEMO_PASSWORD=$PASSWORD"
}

down_quiet() { docker rm -f "$NAME" >/dev/null 2>&1 || true; }

cleanup_on_failure() {
  local rc=$?
  if [ "$rc" -ne 0 ]; then down_quiet; fi
}

case ${1:-} in
  up) up "${2:-12.4}" ;;
  down)
    down_quiet
    rm -rf "$MEDIA"
    ;;
  *)
    log "usage: $0 up [TAG] | down"
    exit 2
    ;;
esac
