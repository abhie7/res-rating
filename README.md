# Food Journal

Restaurants I have eaten at, rated. Live at <https://abhie7.github.io/res-rating/>.

Rust turns the JSON in `data/` into a static website on GitHub Pages. There is no server and no database.

## Adding and editing

Open [Add a review](https://abhie7.github.io/res-rating/edit/), fill in the restaurant and ratings together, and press Create on GitHub while signed in as the repository owner. Issues from other accounts are ignored. To add a photo, drop it into the Photo box on the GitHub page. It is shrunk, and its metadata, including location, is removed. The [workflow](.github/workflows/site.yml) checks that the repository owner submitted it, updates `data/`, publishes the site and closes the issue. If something is wrong, it comments with the reason, and editing the issue tries again.

A publish that failed can be repeated with **Run workflow** on the Actions tab. Nothing is applied twice.

To undo a change, revert its commit.

## Working on it

```sh
scripts/tailwind.sh        # once, downloads the pinned Tailwind binary
cargo test
SITE_URL=http://localhost:8000/res-rating cargo run -p site -- build
```

Serve `dist/` under `/res-rating/` to look at it, for example by linking it into an empty folder and running `python3 -m http.server` there.

- `crates/domain`: data models, rating rules and validation
- `crates/site`: page templates, submission processing and imports
- `static`: Tailwind theme, browser scripts, icons and the service worker

Scores are stored in hundredths, so 375 is 3.75. Rating categories and their weights are in `data/categories.json`. An overall rating written by hand in an old review (`legacy_overall_rating`) always takes priority over the calculated one.

### Importing old reviews

`cargo run -p site -- seed FILE` previews an import, and `--write` saves it. The format is the `Entry` struct in `crates/site/src/seed.rs`. Keep source messages and import files in `seeds/`, which git ignores.

### Custom domain

Set the domain in the repository's Pages settings, then set `SITE_URL` in the workflow's build step.
