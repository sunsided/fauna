# fauna

[![Built with game-toolkit](https://img.shields.io/badge/built%20with-game--toolkit-ffb85c)](https://game-toolkit.dev/)

Trees, bushes, flowers, grass, climbers, moss, mushrooms and cacti from a seed, for
[game-toolkit](https://github.com/sunsided/game-toolkit) games. The same seed always gives the same plant.

![Evening sun through an oak over a meadow of poppies, wooded hills behind](docs/hero.jpg)

| Ivy, Monstera, liana and moss on a wall | Meadow | Monstera deliciosa on a pole |
|---|---|---|
| ![Wall](docs/wall.jpg) | ![Meadow](docs/meadow.jpg) | ![Pole](docs/pole.jpg) |

| Spruces under a low moon | Morning sun through an oak |
|---|---|
| ![Spruces on a hillside at night, wooded hills and the moon behind them](docs/night.jpg) | ![A meadow in the morning, sunrays through an oak](docs/morning.jpg) |

## Try it

The studio runs in the browser at <https://sunsided.github.io/fauna/>. Or run it here:

```sh
task run                              # the studio
task run -- --scene land              # endless land: WASD to travel, Shift to go faster
task run -- --species monstera --seed 7 --pixel
task web                              # in the browser, needs trunk
```

## Use it

fauna runs with any renderer. game-toolkit is the one it ships with: the default feature `toolkit` adds it.

### With game-toolkit

Each frame: `Plants::prepare`, then `Frame::cast_shadows` with `Plants::cast_shadows`, then the game's own
meshes, then `Frame::custom` with `Plants::draw`. `Landscape` fills `Plants` with biomes around the camera.
`studio/src/stage.rs` shows all of it.

The ground can show what each biome's floor looks like: fallen leaves, needles, soil, mud, sand, moss or bark
chips. Give each vertex the shares from `floor::weights`, with the same ground function as the `Land`, through
`render::floor_vertex`, together with the biome's grass, and draw it with `render::floor_material` and a white tint.
Borders blend over a few metres. Where the grass is no longer drawn, the ground takes on its colour.

`examples/ecs_land` runs the same with an ECS: a [sillyecs](https://crates.io/crates/sillyecs) world moves a
walker, and a system of its keeps the land around it. It grows its species while it runs, those around the
walker first. Run it with `task example:ecs`.

### With your own renderer

Turn off the default features; what is left needs only `glam`, `bytemuck` and `libm`, and runs on wasm too.

```toml
fauna = { git = "https://github.com/sunsided/fauna", default-features = false }
```

| You get | From |
|---|---|
| Skeletons, and meshes in three levels of detail | `grow`, `PlantMesh::levels`, `Detail::fit` for your own budget |
| Leaf and bark textures with mip levels, RGBA8 | `Textures::paint` |
| Endless land, biome by biome, square by square around the camera | `Land`, through your `Nursery` and `Garden` |
| Which level of detail to show, and how to blend two | `lod::levels`, `lod::SWITCH`; `lod::next_ease` for a triangle budget |
| What hides behind hills | `horizon::Horizon` with the `Hill`s that `Garden::set_hills` gets |

`examples/own_renderer.rs` uses all of it: `cargo run --release --example own_renderer --no-default-features`.

What stays with game-toolkit, as it runs on the GPU: impostors (baked there), grass (grown in the vertex shader),
wind (in the shaders; the weights are in each `Vertex`), fake far shadows, and culling against the camera.

## How it works

- **Growth** runs on the CPU with a stateless integer hash and `libm`, so that platforms agree to the last bit.
  Golden hashes check this. Grass is computed in the vertex shader.
- **Finishes:** `Natural` and low-poly `Pixel` come from the same skeleton.
- **Levels of detail:** three meshes, chosen by height on screen and blended with a dither. Trees, bushes and
  flowers end as impostors of two triangles; climbers and moss have none.
- **Triangle budget:** `Settings::triangles` caps the meshes in view, 500,000 by default. Crowded views
  switch levels earlier. Grass and shadows are not counted.
- **Occlusion culling:** hills hide the plants and grass behind them. It runs on the CPU and so also works on
  WebGL2. Trees do not hide other trees.

## Limits

- Grass follows the heights at the corners of its tiles, not every bump between them.
- Plants cast real shadows up to `Settings::shadow_reach`, 100 m by default. Beyond it, trees and bushes cast
  a soft spot on the ground instead: two triangles each, stretched away from the sun, without any shadow map.
  Spots ignore slopes and lie flat at the foot of the plant.
- In the browser the studio asks for the GPU that the browser itself uses. On a laptop with two GPUs, Chrome could
  not show what the discrete one drew: the page went black and the device was lost.

## Sources

Only published techniques, and no code, formats, assets or names of other plant tools: Weber and Penn 1995
(branching), Vogel 1979 (flower heads), Luft 2007 (ivy), Lengyel 2001 (shells for moss), Cook et al. 2007
(thinning leaves), Jahrmann and Wimmer 2017 (grass), Jarzynski and Olano 2020 (hash). Patents were not searched;
this is not legal clearance.

## License

Any of [EUPL-1.2](LICENSE-EUPL-1.2), [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE-2.0). The studio's fonts are
under the [SIL Open Font License](studio/assets/fonts/OFL-Alegreya.txt).
