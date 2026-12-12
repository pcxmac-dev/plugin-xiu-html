# Pixel references and display lists

These files come from `xiu/crates/xiu-draw/tests/` in liminal-xiu at
`f171231f026a7c0b8d744fd721ae42decec5a67f` (0BSD). The source paths below
are relative to that directory and match their paths under this crate's `tests/`.

| Source path | Size in CSS pixels | SHA-256 |
| --- | --- | --- |
| `goldens/hello.png` | 320 × 240 | `c8539a467b60b9f330e833cc31d3411fe19654c8aa6820873a6a5f4dc473efb9` |
| `goldens/login.png` | 460 × 300 | `6a32b6cbc6e520eb070d7ff267c08d1cdc23d01d1aaf40945f0751f42dbf508b` |
| `fixtures/hello.lhdl` | 320 × 240 | `ee996c0575033bc191c771c1ed8d8bf2308b7e5295bf6abb721155da498d4921` |
| `fixtures/login.lhdl` | 460 × 300 | `5b68c1e99dd9a4837ed2e9e86248e28769d847c9276d668173cde484f53af2f3` |

The PNGs were blessed with lavapipe in WSL Ubuntu 24.04, Mesa 25.2.8. They are
re-blessed only in liminal-xiu; copied here at a rev bump.

The lists were produced by plugin-xiu-html's CLI at `1a9fe04` with `--fixed-font`.
The hello list uses `marker.png` for its one image URL so it can be compared
across checkouts. The login list is the CLI's original output.
