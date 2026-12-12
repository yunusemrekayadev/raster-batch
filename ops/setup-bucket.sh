#!/bin/sh
set -eu

endpoint="$RASTER_INTERNAL_S3/$RASTER_BUCKET"
request() {
  curl --connect-timeout 2 --max-time 5 --silent --output /dev/null --fail \
    --aws-sigv4 "aws:amz:us-east-1:s3" --user "$S3_ACCESS_KEY:$S3_SECRET_KEY" "$@" "$endpoint"
}

for attempt in $(seq 1 20); do
  if request --head || request --request PUT --data ''; then
    exit 0
  fi
  sleep 2
done

echo "Could not initialize the private S3 bucket." >&2
exit 1
