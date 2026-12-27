import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import capture_scenes  # noqa: E402


class CaptureScenesTest(unittest.TestCase):
    def setUp(self):
        self.data = capture_scenes.load()

    def scene(self, name):
        return next(s for s in self.data["scenes"] if s["name"] == name)

    def test_world_scene_records_every_setting_on_its_command_line(self):
        scene = self.scene("stone-ore-wall")
        # The first variant: the scene's matrix (if any) starts at 1920 x 1080.
        (suffix, settings) = capture_scenes.variants(self.data, scene)[0]
        self.assertIn(suffix, ("", "-1920x1080-guiauto"))
        args = capture_scenes.scene_args(scene, settings)
        joined = " ".join(args)
        for part in [
            "--world capture --new --seed 42 --creative",
            "--size 1920x1080",
            "--gui-scale auto",
            "--time 0.25 --weather clear",
            "--gamerule advance_time=false",
            "--pose 0.5,159.5,12.5,90,0",
            "--no-hud",
            "--animation-time 7.3",
        ]:
            self.assertIn(part, joined)
        # Every filled cell and single placement becomes one --place.
        cells = sum(len(capture_scenes.fill_cells(f)) for f in scene["fill"]) + len(scene["place"])
        self.assertEqual(args.count("--place"), cells)

    def test_fill_is_inclusive_in_any_corner_order(self):
        cells = capture_scenes.fill_cells([1, 5, 0, 0, 5, 1, "stone"])
        self.assertEqual(cells, ["0,5,0,stone", "1,5,0,stone", "0,5,1,stone", "1,5,1,stone"])

    def test_rain_comparisons_support_the_gravel_before_placing_it(self):
        for mode in ("classic", "off", "high"):
            scene = self.scene(f"surfaces-rain-ground-{mode}")
            with self.subTest(scene=scene["name"]):
                cells = [cell for fill in scene["fill"] for cell in capture_scenes.fill_cells(fill)]
                for x in range(-4, -1):
                    for z in range(17):
                        self.assertLess(cells.index(f"{x},148,{z},stone"), cells.index(f"{x},149,{z},gravel"))

    def test_workshop_switch_uses_the_same_world_and_one_click(self):
        before, after = capture_scenes.select(self.data, ["workshop"])
        _, settings = capture_scenes.variants(self.data, before)[0]
        self.assertEqual(settings, capture_scenes.variants(self.data, after)[0][1])
        args = capture_scenes.scene_args(before, settings)
        self.assertEqual(args[args.index("--dimension") + 1], "workshop:rooms/blue_floor")
        self.assertIn("/function workshop:lens", args)
        self.assertNotIn("--new", args)
        self.assertEqual(capture_scenes.scene_args(after, settings), args + ["--press", "mouse.right"])

        with tempfile.TemporaryDirectory() as tmp:
            data = Path(tmp)
            capture_scenes.stage_datapacks(data, settings["datapacks"])
            pack = data / "saves" / "capture" / "datapacks" / "workshop"
            self.assertTrue((pack / "pack.mcmeta").is_file())
            self.assertTrue((pack / "data/workshop/dimension/rooms/blue_floor.json").is_file())
            self.assertTrue((pack / "data/workshop/function/toggle_lens.mcfunction").is_file())
            for invalid in ("../workshop", "missing-pack"):
                with self.assertRaises(SystemExit):
                    capture_scenes.stage_datapacks(data, [invalid])

    def test_ui_scenes_expand_to_both_resolutions_and_scales(self):
        names = [suffix for suffix, _ in capture_scenes.variants(self.data, self.scene("inventory"))]
        self.assertEqual(
            names,
            ["-1920x1080-guiauto", "-1920x1080-gui2", "-1280x720-guiauto", "-1280x720-gui2"],
        )
        _, settings = capture_scenes.variants(self.data, self.scene("inventory"))[3]
        args = capture_scenes.scene_args(self.scene("inventory"), settings)
        self.assertIn("1280x720", args)
        self.assertEqual(args[args.index("--gui-scale") + 1], "2")

    def test_title_scenes_skip_world_settings(self):
        scene = self.scene("world-list")
        _, settings = capture_scenes.variants(self.data, scene)[0]
        args = capture_scenes.scene_args(scene, settings)
        self.assertNotIn("--world", args)
        self.assertNotIn("--time", args)
        self.assertEqual(args[-2:], ["--open-menu", "select"])

    def test_saves_have_fixed_dates_newest_first(self):
        with tempfile.TemporaryDirectory() as tmp:
            saves = Path(tmp)
            capture_scenes.write_saves(saves, self.scene("world-list")["saves"])
            dirs = sorted(saves.iterdir(), key=lambda p: -os.stat(p / "level.txt").st_mtime)
            self.assertEqual(dirs[0].name, "Survival_Island")
            self.assertEqual(int(os.stat(dirs[0] / "level.txt").st_mtime), capture_scenes.SAVE_EPOCH)
            text = (dirs[0] / "level.txt").read_text()
            self.assertTrue(text.startswith("seed=42\n"), text)
            self.assertIn("name=Survival Island\n", text)

    def test_icon_saves_take_their_icon_on_a_first_visit(self):
        scene = self.scene("world-list-icons")
        saves = [s for s in scene["saves"] if "icon" in s]
        self.assertEqual([s["dir"] for s in saves], ["Survival_Island", "Creative_Builds", "Hardcore"])
        args = capture_scenes.icon_args(saves[0], Path("d"), Path("p.png"))
        joined = " ".join(args)
        for part in ["--world Survival_Island", "--world-icon", "--size 640x360", "--rd 4", "--screenshot p.png"]:
            self.assertIn(part, joined)
        self.assertNotIn("--new", args, "the run opens the save written for it")
        with tempfile.TemporaryDirectory() as tmp:
            icons = Path(tmp) / "icons"
            icons.mkdir()
            (icons / "Survival_Island.png").write_bytes(b"png")
            capture_scenes.write_saves(Path(tmp) / "saves", scene["saves"], icons)
            self.assertEqual((Path(tmp) / "saves" / "Survival_Island" / "icon.png").read_bytes(), b"png")
            self.assertFalse((Path(tmp) / "saves" / "Old_World" / "icon.png").exists())

    def test_select_by_name_or_group(self):
        picked = [s["name"] for s in capture_scenes.select(self.data, ["day", "mobs"])]
        expected = [s["name"] for s in self.data["scenes"] if s["name"] == "day" or s.get("group") == "mobs"]
        self.assertEqual(picked, expected)
        self.assertEqual(picked[:3], ["mobs-uneven-ground", "mobs-night", "day"])
        with self.assertRaises(SystemExit):
            capture_scenes.select(self.data, ["nowhere"])

    def test_capture_names_stay_inside_the_output(self):
        for scene in self.data["scenes"]:
            capture_scenes.safe_name(scene["name"])
        for bad in ["../saves", "/tmp/x", "a/b", "..", ".hidden", ""]:
            with self.assertRaises(SystemExit):
                capture_scenes.safe_name(bad)

    def test_scene_list_is_valid_json_with_unique_names(self):
        names = [s["name"] for s in self.data["scenes"]]
        self.assertEqual(len(names), len(set(names)))
        json.dumps(self.data)


if __name__ == "__main__":
    unittest.main()
