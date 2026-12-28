#!/usr/bin/env bash
# Builds the demo repositories the README screenshots are taken of: "tidepool", a small, made-up tide
# forecast service, with a few made-up contributors, branches, tags, merges, a remote that is ahead,
# work in progress, and a copy in the middle of a merge with a conflict.
# Usage: scripts/screenshots/demo.sh <folder>     (the folder is emptied first)
# Your own git config is not used: everything is set up inside <folder>.
set -euo pipefail
out=${1:?usage: demo.sh <folder>}
rm -rf "$out"
mkdir -p "$out"
out=$(cd "$out" && pwd)

export GIT_CONFIG_GLOBAL="$out/gitconfig"
export GIT_CONFIG_NOSYSTEM=1
export GIT_EDITOR=:
git config --global init.defaultBranch main
git config --global commit.gpgsign false
git config --global core.autocrlf false
git config --global advice.detachedHead false
git config --global user.name "Maya Okafor"
git config --global user.email "maya@tidepool.example"

now=$(date +%s)
# commits are spread over the last few weeks, oldest first
step=0
at() { # at <hours ago>
    local t=$((now - $1 * 3600))
    export GIT_AUTHOR_DATE="@$t +0000" GIT_COMMITTER_DATE="@$t +0000"
}
who() { # who <name> <email>
    export GIT_AUTHOR_NAME="$1" GIT_AUTHOR_EMAIL="$2" GIT_COMMITTER_NAME="$1" GIT_COMMITTER_EMAIL="$2"
}
maya() { who "Maya Okafor" "maya@tidepool.example"; }
jonas() { who "Jonas Lindqvist" "jonas@tidepool.example"; }
priya() { who "Priya Raman" "priya@tidepool.example"; }
leo() { who "Léo Marchand" "leo@tidepool.example"; }
commit() { # commit <hours ago> <message>
    at "$1"
    git add -A
    git commit -q -m "$2"
}
w() { # w <file> < content
    mkdir -p "$(dirname "$1")"
    cat > "$1"
}

git init -q --bare "$out/remote.git"
git init -q "$out/tidepool"
cd "$out/tidepool"

maya
w README.md <<'EOF'
# Tidepool

Tide forecasts for the harbour, as a small web service.
EOF
w Cargo.toml <<'EOF'
[package]
name = "tidepool"
version = "0.1.0"
edition = "2024"

[dependencies]
axum = "0.8"
serde = { version = "1", features = ["derive"] }
tokio = { version = "1", features = ["full"] }
EOF
w src/main.rs <<'EOF'
use axum::{Router, routing::get};

mod tides;

#[tokio::main]
async fn main() {
    let app = Router::new().route("/tides", get(tides::today));
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
EOF
w src/tides.rs <<'EOF'
use axum::Json;
use serde::Serialize;

#[derive(Serialize)]
pub struct Tide {
    pub time: String,
    pub height_m: f32,
    pub high: bool,
}

pub async fn today() -> Json<Vec<Tide>> {
    Json(vec![
        Tide { time: "04:12".into(), height_m: 3.8, high: true },
        Tide { time: "10:31".into(), height_m: 0.6, high: false },
    ])
}
EOF
commit 700 "Start the tide service"

jonas
w src/harmonics.rs <<'EOF'
//! Tide heights from harmonic constituents.

/// One constituent: amplitude in metres, speed in degrees per hour, phase in degrees.
pub struct Constituent {
    pub amplitude: f64,
    pub speed: f64,
    pub phase: f64,
}

/// Height above the mean at `hours` after the epoch.
pub fn height(constituents: &[Constituent], hours: f64) -> f64 {
    constituents
        .iter()
        .map(|c| c.amplitude * (c.speed * hours - c.phase).to_radians().cos())
        .sum()
}
EOF
commit 680 "Compute heights from harmonic constituents"

priya
w web/index.html <<'EOF'
<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>Tidepool</title>
  <link rel="stylesheet" href="style.css">
</head>
<body>
  <h1>Today's tides</h1>
  <ul id="tides"></ul>
  <script type="module" src="app.js"></script>
</body>
</html>
EOF
w web/style.css <<'EOF'
body {
  font-family: system-ui, sans-serif;
  margin: 2rem auto;
  max-width: 40rem;
}
EOF
w web/app.js <<'EOF'
const list = document.querySelector("#tides");

export async function load() {
  const tides = await (await fetch("/tides")).json();
  list.innerHTML = tides
    .map((t) => `<li>${t.time}: ${t.height_m} m ${t.high ? "high" : "low"}</li>`)
    .join("");
}

load();
EOF
commit 650 "Add a page listing today's tides"

maya
git tag -a v0.1.0 -m "First release" >/dev/null
at 640
git tag -f -a v0.1.0 -m "First release" >/dev/null

# a feature branch, merged
git checkout -q -b feature/stations
jonas
w src/stations.rs <<'EOF'
use serde::Serialize;

#[derive(Serialize, Clone)]
pub struct Station {
    pub id: &'static str,
    pub name: &'static str,
    pub lat: f64,
    pub lon: f64,
}

pub const STATIONS: &[Station] = &[
    Station { id: "harbour", name: "Harbour entrance", lat: 57.70, lon: 11.94 },
    Station { id: "pier", name: "North pier", lat: 57.71, lon: 11.95 },
];
EOF
commit 600 "List the tide stations"
sed -i 's/mod tides;/mod stations;\nmod tides;/' src/main.rs
commit 590 "Load stations at startup"
git checkout -q main
priya
sed -i 's/max-width: 40rem;/max-width: 42rem;\n  color: #1d2a33;/' web/style.css
commit 580 "Darker text on the tides page"
maya
at 560
git merge -q --no-ff -m "Merge branch 'feature/stations'" feature/stations
git branch -q -d feature/stations

leo
w src/units.rs <<'EOF'
/// Metres to feet, for the imperial view.
pub fn feet(metres: f64) -> f64 {
    metres * 3.28084
}
EOF
commit 520 "Add a metres to feet conversion"
jonas
w src/harmonics.rs <<'EOF'
//! Tide heights from harmonic constituents.

/// One constituent: amplitude in metres, speed in degrees per hour, phase in degrees.
pub struct Constituent {
    pub name: &'static str,
    pub amplitude: f64,
    pub speed: f64,
    pub phase: f64,
}

/// The principal lunar and solar semidiurnal constituents.
pub const M2_SPEED: f64 = 28.984_104;
pub const S2_SPEED: f64 = 30.0;

/// Height above the mean at `hours` after the epoch.
pub fn height(constituents: &[Constituent], hours: f64) -> f64 {
    constituents
        .iter()
        .map(|c| c.amplitude * (c.speed * hours - c.phase).to_radians().cos())
        .sum()
}
EOF
commit 470 "Name the constituents and add M2 and S2 speeds"
priya
w web/app.js <<'EOF'
const list = document.querySelector("#tides");

function row(t) {
  const kind = t.high ? "high" : "low";
  return `<li class="${kind}">${t.time} <b>${t.height_m.toFixed(1)} m</b> ${kind}</li>`;
}

export async function load(station = "harbour") {
  const tides = await (await fetch(`/tides?station=${station}`)).json();
  list.innerHTML = tides.map(row).join("");
}

load();
EOF
commit 430 "Show heights with one decimal and pick the station"
maya
sed -i 's/version = "0.1.0"/version = "0.2.0"/' Cargo.toml
commit 400 "Release 0.2.0"
git tag -a v0.2.0 -m "Stations and the imperial view" >/dev/null

# a branch merged with a merge commit, and work on main meanwhile
git checkout -q -b feature/extremes
jonas
w src/extremes.rs <<'EOF'
use crate::harmonics::{Constituent, height};

/// High and low waters in `0..hours`, found by stepping a minute at a time.
pub fn extremes(c: &[Constituent], hours: f64) -> Vec<(f64, f64, bool)> {
    let step = 1.0 / 60.0;
    let mut out = Vec::new();
    let mut t = step;
    while t < hours {
        let (a, b, n) = (height(c, t - step), height(c, t), height(c, t + step));
        if (b > a && b >= n) || (b < a && b <= n) {
            out.push((t, b, b > a));
        }
        t += step;
    }
    out
}
EOF
commit 360 "Find high and low water"
w tests/extremes.rs <<'EOF'
use tidepool::extremes::extremes;
use tidepool::harmonics::{Constituent, M2_SPEED};

#[test]
fn a_pure_m2_tide_has_two_highs_a_day() {
    let m2 = [Constituent { name: "M2", amplitude: 1.0, speed: M2_SPEED, phase: 0.0 }];
    let highs = extremes(&m2, 24.0).into_iter().filter(|e| e.2).count();
    assert_eq!(highs, 2);
}
EOF
commit 340 "Test high water on a pure M2 tide"
git checkout -q main
leo
sed -i 's/Tide forecasts for the harbour, as a small web service./Tide forecasts for the harbour, as a small web service.\n\nRun it with `cargo run` and open http:\/\/localhost:8080./' README.md
commit 330 "Say how to run it"
maya
at 300
git merge -q --no-ff -m "Merge branch 'feature/extremes'" feature/extremes
git branch -q -d feature/extremes

priya
w web/style.css <<'EOF'
body {
  font-family: system-ui, sans-serif;
  margin: 2rem auto;
  max-width: 42rem;
  color: #1d2a33;
}

li.high b {
  color: #0b6e99;
}

li.low b {
  color: #8a6d1d;
}
EOF
commit 260 "Colour high and low water"
jonas
cat >> src/units.rs <<'EOF'

/// Hours since the epoch to `HH:MM`.
pub fn clock(hours: f64) -> String {
    let minutes = (hours * 60.0).round() as i64;
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}
EOF
commit 220 "Format times as a clock"
maya
sed -i 's/version = "0.2.0"/version = "0.3.0"/' Cargo.toml
commit 190 "Release 0.3.0"
git tag -a v0.3.0 -m "High and low water" >/dev/null

# published: everyone has this
git remote add origin "$out/remote.git"
git push -q -u origin main --tags

# branches of our own
git checkout -q -b feature/moon-phase
leo
w src/moon.rs <<'EOF'
/// Days since the last new moon, from a known new moon (6 January 2000, 18:14 UTC).
pub fn age(days_since_2000: f64) -> f64 {
    const SYNODIC: f64 = 29.530_588;
    (days_since_2000 - 5.76).rem_euclid(SYNODIC)
}

/// Spring tides come a day or two after new and full moon.
pub fn springs(age: f64) -> bool {
    let from_new = age.min(29.53 - age);
    from_new < 2.5 || (age - 14.77).abs() < 2.5
}
EOF
commit 150 "Moon age and spring tides"
git push -q -u origin feature/moon-phase
w src/moon.rs <<'EOF'
/// Days since the last new moon, from a known new moon (6 January 2000, 18:14 UTC).
pub fn age(days_since_2000: f64) -> f64 {
    const SYNODIC: f64 = 29.530_588;
    (days_since_2000 - 5.76).rem_euclid(SYNODIC)
}

/// Spring tides come a day or two after new and full moon.
pub fn springs(age: f64) -> bool {
    let from_new = age.min(29.53 - age);
    from_new < 2.5 || (age - 14.77).abs() < 2.5
}

/// The phase's name, for the page.
pub fn phase_name(age: f64) -> &'static str {
    match age {
        a if a < 1.8 => "new moon",
        a if a < 13.0 => "waxing",
        a if a < 16.5 => "full moon",
        _ => "waning",
    }
}
EOF
commit 120 "Name the moon's phase"
git checkout -q main
git checkout -q -b fix/rounding
priya
sed -i 's/t.height_m.toFixed(1)/(Math.round(t.height_m * 10) \/ 10).toFixed(1)/' web/app.js
commit 100 "Round heights before showing them"
git checkout -q main

# meanwhile on the remote: two commits from someone else (to pull)
git clone -q "$out/remote.git" "$out/elsewhere"
(
    cd "$out/elsewhere"
    jonas
    sed -i 's/"0.0.0.0:8080"/"0.0.0.0:8081"/' src/main.rs
    commit 70 "Listen on port 8081"
    w src/harmonics.rs <<'EOF'
//! Tide heights from harmonic constituents.

/// One constituent: amplitude in metres, speed in degrees per hour, phase in degrees.
pub struct Constituent {
    pub name: &'static str,
    pub amplitude: f64,
    pub speed: f64,
    pub phase: f64,
}

/// The principal lunar and solar semidiurnal constituents.
pub const M2_SPEED: f64 = 28.984_104;
pub const S2_SPEED: f64 = 30.0;
/// The lunar diurnal constituent.
pub const K1_SPEED: f64 = 15.041_069;

/// Height above the mean at `hours` after the epoch.
pub fn height(constituents: &[Constituent], hours: f64) -> f64 {
    constituents.iter().map(|c| c.amplitude * (c.speed * hours - c.phase).to_radians().cos()).sum()
}
EOF
    commit 50 "Add the K1 constituent"
    git push -q origin main
)
rm -rf "$out/elsewhere"
git fetch -q origin

# work in progress: some staged, some not, a new file
maya
w src/tides.rs <<'EOF'
use axum::Json;
use axum::extract::Query;
use serde::{Deserialize, Serialize};

use crate::stations::STATIONS;

#[derive(Serialize)]
pub struct Tide {
    pub time: String,
    pub height_m: f32,
    pub high: bool,
}

#[derive(Deserialize)]
pub struct Params {
    pub station: Option<String>,
}

pub async fn today(Query(params): Query<Params>) -> Json<Vec<Tide>> {
    let station = params.station.as_deref().unwrap_or("harbour");
    let _known = STATIONS.iter().any(|s| s.id == station);
    Json(vec![
        Tide { time: "04:12".into(), height_m: 3.8, high: true },
        Tide { time: "10:31".into(), height_m: 0.65, high: false },
    ])
}
EOF
git add src/tides.rs
sed -i 's/let _known = STATIONS.iter().any(|s| s.id == station);/if !STATIONS.iter().any(|s| s.id == station) {\n        return Json(Vec::new());\n    }/' src/tides.rs
w web/app.js <<'EOF'
const list = document.querySelector("#tides");
const units = localStorage.getItem("units") ?? "metric";

function height(m) {
  return units === "imperial" ? `${(m * 3.28084).toFixed(1)} ft` : `${m.toFixed(1)} m`;
}

function row(t) {
  const kind = t.high ? "high" : "low";
  return `<li class="${kind}">${t.time} <b>${height(t.height_m)}</b> ${kind}</li>`;
}

export async function load(station = "harbour") {
  const tides = await (await fetch(`/tides?station=${station}`)).json();
  list.innerHTML = tides.map(row).join("");
}

load();
EOF
w CHANGELOG.md <<'EOF'
# Changelog

## Unreleased
- Pick a station with `?station=`
- Heights in feet for the imperial view
EOF

# a copy in the middle of a merge, with a conflict, for the merge tool
git clone -q "$out/remote.git" "$out/tidepool-merge"
(
    cd "$out/tidepool-merge"
    git checkout -q -b feature/rounding
    priya
    sed -i 's/height_m: 3.8, high: true/height_m: 3.82, high: true/; s/height_m: 0.6, high: false/height_m: 0.58, high: false/' src/tides.rs
    commit 40 "Two decimals for today's heights"
    git checkout -q main
    maya
    sed -i 's/height_m: 3.8, high: true/height_m: 3.9, high: true/; s/height_m: 0.6, high: false/height_m: 0.5, high: false/' src/tides.rs
    commit 30 "Use the corrected chart datum"
    git merge -q feature/rounding >/dev/null 2>&1 || true
)
echo "built $out/tidepool and $out/tidepool-merge"
