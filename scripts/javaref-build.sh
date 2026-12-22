#!/usr/bin/env bash
# Build /home/user/java, the Java reference tree kept in the Boat snapshot voxelcraft-javaref.
# scripts/boat-javaref.sh --save runs this inside a fresh sandbox, beside boat-packages.sh;
# docs/development.md#java-reference-on-boat describes the result. Nothing here is committed:
# Mojang's jars and their decompiled source stay on Boat.
#
#   javaref-build.sh [COMMIT]   COMMIT is recorded in the tree's README.md
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
commit=${1:-unknown}
root=/home/user/java
jdk=openjdk-25-jdk-headless   # 26.x class files are version 69 (Java 25)
vineflower=1.11.1
vineflower_sha256=a615d07ddbbcd489369674f40e42df639c32be95410890b38f173d5c1e2ea39c
# One line per reference release: the version, then the SHA-1 of its piston-meta version file,
# its client jar and its server jar (tests/fixtures/java/<version>/README.md and
# tools/extract_java_registry_names.py name the same jars). Mojang's download URLs are
# addressed by these, so a line pins the release. Add a line and save again for a new release.
releases=(
    "26.3 702fe59163c6ee6578607daa85811d9bc9c7cc40 e877b6a07acd633fb3bb475002175cec036e7b87 33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c"
    "26.4 f28593f100192e4ff35c66734d29aad86fc7afd8 4c2bf9e253762186ec9d85a4583ace96caa2a82e 61082a6d523bb729ae1e775a0c3c74bdee576c27"
    "26.4.1 2e78ccd27d8b41f8450ba452a9d47689ee544578 c51ee711a01fe08367403248f57ab6be85b372ac 20079a472e74225dc17f924ae69eb7710b372f58"
)
say() { echo "javaref-build: $*" >&2; }
# fetch URL FILE sha1|sha256 DIGEST [sfw]: download and check the digest.
fetch() {
    ${5:+"$5"} curl -fsSL --retry 3 -o "$2" "$1"
    echo "$4  $2" | "${3}sum" -c --quiet - >&2
}

[ ! -e "$root" ] || { say "$root exists already; this builds into a fresh sandbox"; exit 2; }
mkdir -p "$root"
# The helper bootstraps Socket Firewall. It doesn't cover apt-get, and says so.
bash "$here/boat-packages.sh" "$jdk"
javap -version 2>&1 | grep -q '^25\.' || { say "javap isn't JDK 25: $(javap -version 2>&1)"; exit 1; }
# From Maven Central through Socket Firewall, and pinned by digest as well.
fetch "https://repo1.maven.org/maven2/org/vineflower/vineflower/$vineflower/vineflower-$vineflower.jar" \
    "$root/vineflower-$vineflower.jar" sha256 "$vineflower_sha256" sfw

listing=""
for release in "${releases[@]}"; do
    read -r version meta client server <<<"$release"
    say "$version"
    mkdir "$root/$version"
    cd "$root/$version"
    fetch "https://piston-meta.mojang.com/v1/packages/$meta/$version.json" version.json sha1 "$meta"
    if [ "$(jq -r .downloads.client.sha1 version.json)" != "$client" ] \
        || [ "$(jq -r .downloads.server.sha1 version.json)" != "$server" ]; then
        say "$version: version.json names other jars than the pinned ones"; exit 1
    fi
    fetch "$(jq -r .downloads.client.url version.json)" client.jar sha1 "$client"
    fetch "$(jq -r .downloads.server.url version.json)" server.jar sha1 "$server"
    # sounds.json ships in the asset index, not in a jar.
    fetch "$(jq -r .assetIndex.url version.json)" asset-index.json sha1 "$(jq -r .assetIndex.sha1 version.json)"
    sounds=$(jq -r '.objects["minecraft/sounds.json"].hash' asset-index.json)
    fetch "https://resources.download.minecraft.net/${sounds:0:2}/$sounds" sounds.json sha1 "$sounds"
    rm asset-index.json
    # The data generator's reports. Running the bundler also unpacks it here: libraries/ and
    # versions/<version>/server-<version>.jar, the jar that holds the server's classes.
    java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports --output generated \
        >generated.log 2>&1 || { tail -20 generated.log >&2; say "$version: the data generator failed"; exit 1; }
    rm -rf logs
    # Vineflower writes each jar's source beside a copy of its other files (assets/, data/).
    for side in client server; do
        jar=client.jar
        [ "$side" = client ] || jar=versions/$version/server-$version.jar
        java -Xmx5g -jar "$root/vineflower-$vineflower.jar" -log=WARN "$jar" "$side" >"vineflower-$side.log" 2>&1 \
            || { tail -20 "vineflower-$side.log" >&2; say "$version: decompiling $jar failed"; exit 1; }
        [ -s "$side/net/minecraft/world/level/block/Block.java" ] \
            || { say "$version: $side/ has no net/minecraft/world/level/block/Block.java"; exit 1; }
    done
    [ -s generated/reports/blocks.json ] || { say "$version: no generated/reports/blocks.json"; exit 1; }
    listing+="| $version | \`$client\` | \`$server\` | $(find client -name '*.java' | wc -l) | $(find server -name '*.java' | wc -l) |"$'\n'
done

cat >"$root/README.md" <<EOF
# Java reference

Built $(date -u +%Y-%m-%d) by VoxelCraft's \`scripts/boat-javaref.sh --save\` at commit $commit,
from Mojang's official jars with Vineflower $vineflower and $(java -version 2>&1 | head -1).
Read it in place; nothing under this folder may be committed to VoxelCraft.

| Version | Client jar SHA-1 | Server jar SHA-1 | Client source files | Server source files |
| --- | --- | --- | --- | --- |
$listing
Each \`<version>/\` holds:

- \`client.jar\` and \`server.jar\` (the bundler), as downloaded, and \`version.json\`, the
  piston-meta version file they came from.
- \`client/\`: the client jar decompiled, with its \`assets/\` and \`data/\` beside
  \`net/minecraft/\` and \`com/mojang/\`.
- \`server/\`: the server's own jar decompiled, with its \`data/\`.
- \`versions/<version>/server-<version>.jar\` and \`libraries/\`: the bundler unpacked. Pass the
  first to \`javap -classpath\`; a program compiled against the server needs both.
- \`generated/reports/\`: the data generator's reports (\`blocks.json\`, \`registries.json\`,
  \`commands.json\`, \`packets.json\` and more).
- \`sounds.json\`: \`minecraft/sounds.json\` from the asset index.
- \`vineflower-client.log\`, \`vineflower-server.log\` and \`generated.log\`: what the tools printed.
  A method Vineflower couldn't decompile is marked \`\$VF: Couldn't be decompiled\` in the
  source; read it with \`javap -c\` instead.

\`java\`, \`javac\` and \`javap\` are JDK 25. \`../vineflower-$vineflower.jar\` decompiles again with
other options.
EOF
say "built $root ($(du -sh "$root" | cut -f1))"
