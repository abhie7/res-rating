# Food Journal

Restaurants I have eaten at, rated. Live at <https://abhie7.github.io/res-rating/>.

Rust turns the JSON in `data/` into a static website on GitHub Pages. There is no server and no database.

## Adding and editing

Open [Add a review](https://abhie7.github.io/res-rating/edit/) and press Save. The first time on each device, the page explains how to create a GitHub key that can only change this repository.

Saving commits to `main` from the browser, and the [workflow](.github/workflows/site.yml) publishes the result a minute or two later. Until then, the browser that saved shows the finished pages itself. The checks and pages come from the same Rust code as the build, compiled to WebAssembly.

To undo a change, revert its commit. To repeat a failed publish, use **Run workflow** on the Actions tab. To stop a lost device from editing, delete its key in GitHub's settings.

## Working on it

```sh
scripts/tailwind.sh        # once, downloads the pinned Tailwind binary
cargo test
cargo run -p site -- serve # http://localhost:4321
```

The local copy works like the real one, but saves change the files in `data/` on your computer. Commit and push them to publish. Run `git pull` first, because saves on the live site add commits.

- `crates/domain`: data models, rating rules and validation
- `crates/site`: page templates, saving, the build, the local server and imports
- `static`: Tailwind theme, browser scripts, icons and the service worker

Scores are stored in hundredths, so 375 is 3.75. Rating categories and their weights are in `data/categories.json`. An overall rating written by hand in an old review (`legacy_overall_rating`) always takes priority over the calculated one.

### Importing old reviews

`cargo run -p site -- seed FILE` previews an import, and `--write` saves it. The format is the `Entry` struct in `crates/site/src/seed.rs`. Keep source messages and import files in `seeds/`, which git ignores.

### Custom domain

Set the domain in the repository's Pages settings, then set `BASE_PATH` to `/` in the workflow's build step.
