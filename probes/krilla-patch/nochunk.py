# Makes a scratch copy of vendor/krilla stock as to chunks: a stream's chunk is made without room for the
# stream, as krilla 0.8.2 does. Only the one function of the patch's chunk hunk (serialize.rs) is undone.
# usage: python3 nochunk.py SCRATCH_PROBE_DIR   (its Cargo.toml's krilla path becomes ./krilla)
import pathlib
import sys

root = pathlib.Path(sys.argv[1])
ser = root / "krilla/src/serialize.rs"
text = ser.read_text()
old = "Chunk::with_settings_and_capacity(settings, len.saturating_add(1024))"
assert text.count(old) == 1, "the chunk hunk is not as expected"
ser.write_text(text.replace(old, "{ let _ = len; Chunk::with_settings(settings) }"))
toml = root / "Cargo.toml"
t = toml.read_text()
assert t.count('path = "../../vendor/krilla"') == 1
toml.write_text(t.replace('path = "../../vendor/krilla"', 'path = "krilla"'))
