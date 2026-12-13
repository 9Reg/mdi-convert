# wine-mdi2tif probe

Runs Microsoft's "MDI to TIFF File Converter" (MDI2TIF.EXE, Download Center id 30328, 2012 build)
under Wine in an amd64 Docker container (emulated on Apple Silicon), headless via xvfb.
Purpose: a possible decoding oracle for MDI page codes 34718 and 34720.

- Installer: https://download.microsoft.com/download/8/e/0/8e055361-8cc8-4dd5-93d6-09c85c8df21e/MDI2TIFConverter.exe
- Size 2003848 bytes; SHA-256 4920630c22520361e259e9f6b69a040a70619e39baeff865f738d8d8cbf82a59
- The Dockerfile fetches it by URL and checks the hash; the binary is not committed.
- It is a self-extracting cab holding modiconv.msi; `7z x` then `wine msiexec /i modiconv.msi /qn` installs
  MDI2TIF.EXE, MDTFCORE.DLL, MDTFINK.DLL, MSPTLS.DLL, RICHED20.DLL into `C:\Program Files\modiconv`.
- Licence: see Microsoft's terms (kept locally, not committed): no reverse engineering, no publishing the
  software for others to copy. Only run the binary; never disassemble it.

Command line: `mdi2tif.exe -source <file|dir> -log <logfile> [-dest <file|dir>] [-overwrite] [-subfolders] [-discardannot]`
(`-source` and `-log` required).

Run: `./run.sh /abs/input/folder /abs/output/folder` (input mounted read-only; image tag `mdi2tif-wine:probe`).

## Result (2026-11-23)

Install works, the exe starts and prints its usage, reads the MDI (vector and raster samples alike),
then every conversion ends in the log line "Cannot save the file." and no TIFF is written.
Not read-only-mount related (same with the input copied into the prefix, file or folder destination, -overwrite).
Wine logs show COM classes {e3d5d93c-...} (looked up by MDTFCORE.DLL) and {3336b8bf-...} (MDTFINK.DLL)
"not registered"; regsvr32 of those DLLs succeeds but does not register them, and MSPTLS.DLL has no
DllRegisterServer. A missing Windows/Office component (MODI) is the likely cause; not identified.

### Second attempt (2026-11-23): still no TIFF
- MSI has no class/registry/selfreg/custom-action tables: nothing to apply. regsvr32 registers the DLLs' own classes only.
- The two CLSIDs are client-side constants: e3d5d93c in MDTFCORE (next to the Windows Tablet PC Ink GUIDs, e.g. InkDisp) and 3336b8bf in MDTFINK ("Office Document Imaging Ink Library"). Neither is shipped in the package, so they are most likely classes of the Windows Tablet PC Ink runtime.
- Wine trace: the page is rendered (GDI, ~1300 strips), the temp file gets only a TIFF-like header, the ink class lookup (3336b8bf) fails repeatedly, the converter aborts, deletes the temp file and logs "Cannot save the file." No exception, no encoder call is ever reached.
- No effect: winetricks vcrun2005, gdiplus, windowscodecs, msxml3, riched20, mfc42; pointing both CLSIDs at the package's own DLLs.
- Untried: newer Wine / win64 (Wine has no Ink API in any version); Microsoft's Tablet PC Ink runtime in the prefix (no stable download URL found).
