#!/bin/sh
# Download the pinned Tailwind standalone binary into .tools/ and verify it.
set -eu
cd "$(dirname "$0")/.."
version=v4.3.5
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) file=tailwindcss-macos-arm64 sum=f3f4f5d1727e2b693b8f1c9a1492b5dd87008c86ea286bee1589cb458e6235fc ;;
  Darwin-x86_64) file=tailwindcss-macos-x64 sum=a63702686a3ed048b3135d84a73be49ea9d47f880c9b20e54b3ef60934ad8cdf ;;
  Linux-x86_64) file=tailwindcss-linux-x64 sum=e47695cee3f0d90623a91f3939b08bdee610eb5ad99340adff9d4145b284d6cc ;;
  Linux-aarch64) file=tailwindcss-linux-arm64 sum=ffcd0d21dbd7c605dc12743ff0c0b47debc963c86b399674084c1c8f2c96ecad ;;
  *) echo "Unsupported platform" >&2; exit 1 ;;
esac
mkdir -p .tools
curl -sSfL -o .tools/tailwindcss.tmp "https://github.com/tailwindlabs/tailwindcss/releases/download/$version/$file"
echo "$sum  .tools/tailwindcss.tmp" | shasum -a 256 -c - >/dev/null
chmod +x .tools/tailwindcss.tmp
mv .tools/tailwindcss.tmp .tools/tailwindcss
echo "Installed Tailwind $version"
