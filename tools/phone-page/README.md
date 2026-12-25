# The game on a phone

One page with the game and a painted place in it, that needs nothing from anywhere else. The left thumb walks and a swipe
of the right one turns; on a computer the keys are the game's own.

    rustup target add wasm32-unknown-unknown          (once)
    cargo build --release --target wasm32-unknown-unknown
    python3 page/make.py ../../places/outside.place walk.html 220

The last number is how many megabytes a phone is asked for before anything opens, so that one without them says so. A place
painted with `BAKER_FINE=0.55` (see `../alley-baker`) is half as big and looks the same on a phone's screen.

`page/try_page.js`, `page/walk_page.js` and `page/idle_page.js` open the page in Chromium as a phone would and walk about in it
(they want Playwright).
