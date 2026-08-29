#!/usr/bin/env bash
# Re-encode the movie library into a decode-friendly form, preserving relative
# paths and extensions so no game script needs to change.
#
#   mp4  -> H.264 8-bit  (fast to decode everywhere, VideoToolbox-friendly)
#   webm -> VP9 8-bit    (webm containers cannot hold H.264)
#
# All outputs use:
#   - 8-bit 4:2:0 (the game renders to 8-bit RGBA; 10-bit only slows decoding)
#   - a short keyframe interval (-g 30, one per second) so seeking and the
#     ping-pong reverse playback stop re-decoding long GOPs
#   - the long side capped at MAX_LONG_SIDE (default 1920), never upscaled
#
# Non-destructive: writes into OUT_DIR mirroring SRC_DIR. Re-runs skip files
# that already exist in OUT_DIR, so an interrupted run can be resumed.
# After spot-checking the results, swap the directories yourself.
#
# Usage:
#   scripts/reencode_movies.sh SRC_DIR OUT_DIR [MAX_LONG_SIDE]
# Example:
#   scripts/reencode_movies.sh resources/movies /Volumes/big/movies_reencoded 1920

set -u

SRC_DIR=${1:?usage: reencode_movies.sh SRC_DIR OUT_DIR [MAX_LONG_SIDE]}
OUT_DIR=${2:?usage: reencode_movies.sh SRC_DIR OUT_DIR [MAX_LONG_SIDE]}
MAX_LONG_SIDE=${3:-1920}

SRC_DIR=$(cd "$SRC_DIR" && pwd)
mkdir -p "$OUT_DIR"
OUT_DIR=$(cd "$OUT_DIR" && pwd)

if [[ "$SRC_DIR" == "$OUT_DIR" ]]; then
    echo "error: OUT_DIR must differ from SRC_DIR (this script never overwrites sources)" >&2
    exit 1
fi

# Cap the long side at MAX_LONG_SIDE, keep aspect, keep dimensions even, never upscale.
SCALE="scale=w='if(gt(iw,ih),min(${MAX_LONG_SIDE},iw),-2)':h='if(gt(iw,ih),-2,min(${MAX_LONG_SIDE},ih))':force_divisible_by=2"

failures=()
done_count=0
skip_count=0

while IFS= read -r -d '' src; do
    rel=${src#"$SRC_DIR"/}
    out="$OUT_DIR/$rel"
    mkdir -p "$(dirname "$out")"

    if [[ -s "$out" ]]; then
        skip_count=$((skip_count + 1))
        continue
    fi

    case "$src" in
        *.mp4)
            codec_args=(-c:v libx264 -preset slow -crf 18 -movflags +faststart)
            ;;
        *.webm)
            codec_args=(-c:v libvpx-vp9 -crf 32 -b:v 0 -row-mt 1 -cpu-used 2)
            ;;
    esac

    echo ">>> $rel"
    if ffmpeg -nostdin -hide_banner -loglevel error -y -i "$src" \
        -map 0:v:0 -map '0:a?' -sn -dn \
        -vf "$SCALE" -pix_fmt yuv420p -g 30 \
        "${codec_args[@]}" \
        -c:a copy \
        "$out"; then
        done_count=$((done_count + 1))
    else
        # Some sources may carry audio the target container rejects; retry re-encoding it.
        case "$src" in
            *.mp4)  audio_retry=(-c:a aac -b:a 192k) ;;
            *.webm) audio_retry=(-c:a libopus -b:a 160k) ;;
        esac
        if ffmpeg -nostdin -hide_banner -loglevel error -y -i "$src" \
            -map 0:v:0 -map '0:a?' -sn -dn \
            -vf "$SCALE" -pix_fmt yuv420p -g 30 \
            "${codec_args[@]}" \
            "${audio_retry[@]}" \
            "$out"; then
            done_count=$((done_count + 1))
        else
            rm -f "$out"
            failures+=("$rel")
        fi
    fi
done < <(find "$SRC_DIR" \( -name '*.mp4' -o -name '*.webm' \) -type f -print0)

echo
echo "re-encoded: $done_count   skipped (already present): $skip_count   failed: ${#failures[@]}"
for rel in ${failures[@]+"${failures[@]}"}; do
    echo "FAILED: $rel"
done
[[ ${#failures[@]} -eq 0 ]]
