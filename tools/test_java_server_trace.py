"""Exercise the Java trace runner without starting a real server."""

import io
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, call, patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import java_server_trace as trace


class ServerTrace(unittest.TestCase):
    def test_relative_jar_and_empty_server_settings(self):
        jar = Path("relative/server.jar")
        process = Mock(stdout=io.StringIO("Done (1s)\ntrace-mark-1\ntrace-mark-2\n"))
        process.poll.return_value = 0

        def launch(command, *, cwd, **kwargs):
            self.assertEqual(command[command.index("-jar") + 1], str(jar.resolve()))
            properties = (cwd / "server.properties").read_text().splitlines()
            self.assertIn("pause-when-empty-seconds=0", properties)
            return process

        with patch.object(trace.subprocess, "Popen", side_effect=launch):
            rows = list(trace.trace(jar, {"setup": ["time query time"], "ticks": 0}))
        self.assertEqual(rows, [{"tick": 0, "setup": []}])
        writes = process.stdin.write.call_args_list
        self.assertLess(writes.index(call("gamerule advance_time false\n")), writes.index(call("time query time\n")))

    def test_failed_launch_reports_output_instead_of_waiting_for_ready(self):
        process = Mock(stdout=io.StringIO("Error: Unable to access jarfile\n"))
        process.poll.return_value = 1
        wait_for = trace.Server.wait_for

        def short_wait(server, done, timeout):
            # Bound a regression to one second instead of the ten-minute startup timeout.
            return wait_for(server, done, 1)

        with tempfile.TemporaryDirectory() as scratch, patch.object(trace.subprocess, "Popen", return_value=process):
            with patch.object(trace.Server, "wait_for", short_wait):
                with self.assertRaisesRegex(RuntimeError, "Unable to access jarfile"):
                    trace.Server(Path("server.jar"), Path(scratch))
        process.stdin.close.assert_called_once()

    def test_shutdown_cannot_mask_a_server_error_during_a_trace(self):
        process = Mock(stdout=io.StringIO("Done (1s)\ntrace-mark-1\nServer crashed during setup\n"))
        process.poll.return_value = None

        def write(line):
            if line == "stop\n":
                raise BrokenPipeError

        process.stdin.write.side_effect = write
        process.stdin.close.side_effect = BrokenPipeError
        with patch.object(trace.subprocess, "Popen", return_value=process):
            with self.assertRaisesRegex(RuntimeError, "Server crashed during setup"):
                list(trace.trace(Path("server.jar"), {"setup": ["time query time"], "ticks": 0}))
        process.stdin.close.assert_called_once()
        process.wait.assert_called_once_with()


if __name__ == "__main__":
    unittest.main()
