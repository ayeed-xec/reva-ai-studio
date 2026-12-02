# Open questions

Questions raised while building. Each names the work package that raised it and what is blocked. Questions known at design time are in ARCHITECTURE.md section 15.

## WP-13 JupyterHub on rivo

1. **Package mirror for student containers.** Containers have no route to the internet; `pip install` goes to the edge at `/pypi/`, which forwards to the mirror given to `install.sh`. Which mirror serves rivo (a local bandersnatch or devpi, or one the university runs), and does it publish a PEP 503 index at `<root>/simple/` with file links under the same root? Blocks: installing extra packages in server notebooks. Labs that use only the image's libraries are not blocked.
2. **Who owns the file store.** The hub reads lab bundles from `STUDIO_BLOB_ROOT` and `install.sh` adds `reva-hub` to the `reva-studio` group when that group exists. The store must be group-readable for server labs to open with their bundle. Blocks: server labs with a bundle, once the store's owner is fixed by the host install (WP-52).
