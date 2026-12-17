# fauna

Trees, bushes, flowers, grass, climbers and moss from a seed, for
[game-toolkit](https://github.com/sunsided/game-toolkit) games. The same seed always gives the same plant.

![A meadow with oaks in front of wooded hills](docs/land.jpg)

| Ivy, Monstera, liana and moss on a wall | Meadow | Monstera deliciosa on a pole |
|---|---|---|
| ![Wall](docs/wall.jpg) | ![Meadow](docs/meadow.jpg) | ![Pole](docs/pole.jpg) |

## Status

The crate needs `Frame::cast_shadows`, which no release of game-toolkit has yet. `Cargo.toml` takes game-toolkit
from its branch `feature/shadow-hook` on GitHub until then.

## Try it

```sh
task run                              # the studio
task run -- --scene land              # endless land: WASD to travel, Shift to go faster
task run -- --species monstera --seed 7 --pixel
task web                              # in the browser, needs trunk
```

## Use it

Only the generator, without a renderer (`default-features = false`):

```rust
use fauna::{Finish, PlantMesh, Seed, species};

let levels = PlantMesh::levels(&species::oak(), Seed(42), None, Finish::Natural);
```

In a game, each frame: `Plants::prepare`, then `Frame::cast_shadows` with `Plants::cast_shadows`, then the
game's own meshes, then `Frame::custom` with `Plants::draw`. `Landscape` fills `Plants` with biomes around the
camera. `studio/src/stage.rs` shows all of it.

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
- The browser has been checked on WebGL2 only. WebGPU has not drawn a picture yet: Chrome's WebGPU failed on the
  test machine, even for an empty page.

## Sources

Only published techniques, and no code, formats, assets or names of other plant tools: Weber and Penn 1995
(branching), Vogel 1979 (flower heads), Luft 2007 (ivy), Lengyel 2001 (shells for moss), Cook et al. 2007
(thinning leaves), Jahrmann and Wimmer 2017 (grass), Jarzynski and Olano 2020 (hash). Patents were not searched;
this is not legal clearance.

## License

Any of [EUPL-1.2](LICENSE-EUPL-1.2), [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE-2.0). The studio's fonts are
under the [SIL Open Font License](studio/assets/fonts/OFL-Alegreya.txt).
