"""Java fixture validation with synthetic inputs, without a JDK or game files."""

import gzip
import hashlib
import json
import struct
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import extract_java_combat_fixtures as combat
import extract_java_end_fixtures as end
import extract_java_resource_pack_fixtures as packs


class ArmorTypes(unittest.TestCase):
    def test_every_slot_is_required_even_when_body_is_present(self):
        units = {"helmet": 11, "chestplate": 16, "leggings": 15, "boots": 13, "body": 16}
        entries = {
            name: f"// String {name.upper()}\n iconst_0\n getstatic EquipmentSlot.SLOT:...\n bipush {value}\n"
            for name, value in units.items()
        }
        self.assertEqual(combat.armor_durability_units("".join(entries.values())), units)
        for missing in entries:
            with self.subTest(missing=missing), self.assertRaisesRegex(ValueError, "armor type"):
                combat.armor_durability_units("".join(row for name, row in entries.items() if name != missing))


class EndTemplate(unittest.TestCase):
    def test_byte_array_skip_preserves_the_next_tag(self):
        for payload in (b"", b"x", b"\x00\x00\x00\x00", b"abcdef"):
            with self.subTest(payload=payload):
                # Root compound, byte array "x", int "y" and end tag.
                data = b"\x0a\x00\x00\x07\x00\x01x" + struct.pack(">i", len(payload)) + payload
                data += b"\x03\x00\x01y\x00\x00\x00\x2a\x00"
                self.assertEqual(end.nbt(gzip.compress(data)), {"x": None, "y": 42})

    def test_byte_array_cannot_skip_backwards_or_past_the_end(self):
        for length in (-1, 2):
            with self.subTest(length=length), self.assertRaisesRegex(ValueError, "byte array length"):
                end.Reader(struct.pack(">i", length) + b"x").payload(7)


class ResourcePacks(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.client = Path(folder.name) / "client.jar"
        self.sounds = Path(folder.name) / "sounds.json"
        self.sounds.write_bytes(b'{"test":{"sounds":["test"]}}')
        self.output = Path(folder.name) / "fixture.json"
        self.output.write_text("original")

    def client_jar(self, version):
        metadata = {"id": version, "pack_version": {"resource_major": 97, "resource_minor": 1}}
        with zipfile.ZipFile(self.client, "w") as jar:
            jar.writestr("version.json", json.dumps(metadata))
            jar.writestr("assets/minecraft/lang/en_us.json", '{"gui.done":"Done"}')
            jar.writestr("assets/minecraft/items/test.json", '{"model":{"type":"minecraft:model","model":"item/test"}}')
            jar.writestr(
                "assets/minecraft/models/item/test.json",
                '{"parent":"item/generated","textures":{"layer0":"item/test"}}',
            )
            jar.writestr("assets/minecraft/models/item/generated.json", "{}")
        return hashlib.sha1(self.client.read_bytes()).hexdigest()

    def test_an_unpacked_directory_or_unpinned_jar_cannot_replace_the_fixture(self):
        self.client_jar("26.3")
        for path in (self.client.parent, self.client):
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "client"):
                packs.main(path, self.sounds, self.output)
            self.assertEqual(self.output.read_text(), "original")

    def test_version_is_checked_even_if_the_digest_matches(self):
        with patch.object(packs, "CLIENT_SHA1", self.client_jar("26.4")):
            with self.assertRaisesRegex(ValueError, "version.json"):
                packs.main(self.client, self.sounds, self.output)
        self.assertEqual(self.output.read_text(), "original")

    def test_unpinned_sounds_cannot_replace_the_fixture(self):
        with patch.object(packs, "CLIENT_SHA1", self.client_jar("26.3")):
            with self.assertRaisesRegex(ValueError, "sounds.json"):
                packs.main(self.client, self.sounds, self.output)
        self.assertEqual(self.output.read_text(), "original")

    def test_metadata_and_items_come_from_the_verified_jar(self):
        digest = self.client_jar("26.3")
        sounds_digest = hashlib.sha1(self.sounds.read_bytes()).hexdigest()
        with patch.multiple(packs, CLIENT_SHA1=digest, OLD_SOUNDS_SHA1=sounds_digest):
            with patch.object(packs, "png_rgb", return_value=[]):
                packs.main(self.client, self.sounds, self.output)
        result = json.loads(self.output.read_text())
        self.assertEqual(result["reference"], "Minecraft Java Edition 26.3")
        self.assertEqual(result["client_sha1"], digest)
        self.assertEqual(result["resource_pack_format"], [97, 1])
        self.assertEqual(result["items"], {"test": "item/test"})
        self.assertEqual(result["strings"], {"gui.done": "Done"})
        self.assertEqual(result["sound_weights"], {"test": 1})


if __name__ == "__main__":
    unittest.main()
