# alley-baker

This paints a stretch of the film's avenue at night, with the alley off it, once, a flat side at a time, with the film's
own painter and lamps. It writes the file that the game walks about in: `places/outside.place`.

## What is listed by hand, and what is not

The street is not listed anywhere. `src/city.rs` asks the film's own code for its plan (kerbs, crossings, building
lines), its houses and each of their faces, its towers, and its list of things. From those it works out what to
paint, how sharp, from how many ways round, and what stops a walker:

- a thing that is mostly flat sides, or a few posts and what they carry (a car, a stoop, an awning, a mailbox, a
  traffic signal, a sign that sticks out, a street lamp), is hung as those sides, each where it is. What is left of it
  goes three ways: a post stands as a sharp picture that turns to face whoever looks (four of them, a quarter turn
  apart, where it is near by, so that its light side stays where it is), a bar that reaches out (a signal's arm, a
  lamp's, a sign's bracket) hangs as a sheet along itself, and a glow stands as a soft picture where it glows;
- a glow's colours are taken from the film's own picture, painted once with the glow and once without it from where
  the game's picture is painted: a glow lightens a dark thing more than a pale one, and a picture in the game has one
  share of see-through for all three colours. A glow on a face (a traffic light, a glowing sign) is painted every
  twelve degrees and only from in front of its face; one that hangs in the air (a lamp's) all round;
- anything else (a tree) is a cut-out painted from all the ways it can be seen from, with the post it stands on as a
  sharp picture of its own;
- a railing's bars are painted on both sides of it;
- each wall of a tower hangs where it stands, to its top, and what is too far off for that is painted through the
  film's own lens, a part at a time, so that far towers keep their lit windows;
- whoever the film would draw in the middle of a step is somebody, and is left out wherever a walker can come within
  14 m: nobody stands as still as that;
- what stops a walker is whatever of a thing's pictures is solid between knee and head height, the houses' own
  outlines, and the ends of the stretch. A small thing is one box, and so are the parts of a thing that touch (each
  post of a flight of steps). What a thing fences in on three sides (the subway stair) is closed, and so is a slot
  between two things that is narrower than 0.3 m. What stands more than a metre from ground that can be walked on
  stops nobody and is left out.

Only the alley is still listed by hand, in `src/alley_list.rs`, and the six boxes that stop a walker inside it are in
`src/main.rs`.

## To run it

Put the two repositories side by side, `heiscoming-main` (the film's; made with commit b428733) and this one. Then, from
inside this folder:

    cargo run --release -- bake ../../places/outside.place

That paints the alley's own block, with the streets across at either end of it. It took about 25 minutes on four
cores the first time: 10,000 pictures, 162 million dots, a file of 42 MB. What it has painted it keeps in `kept/`, so
the next time only what has changed is painted again (the listing and the cutting still take about five minutes).

More of the avenue, as the film counts its blocks (the alley's is 0; the film has lamps from -3 to 3):

    BAKER_BLOCKS="-1 1" cargo run --release -- bake three-blocks.place

Each block costs about as much again in time and in file. The game holds a place of any size in about the same
memory, because it unpacks only what is near.

A lighter place for a phone's page:

    BAKER_FINE=0.55 cargo run --release -- bake lighter.place

## What else it can do

    cargo run --release -- compare ../../places/outside.place out.png 0 50 90
        the game's picture on the left and the film's on the right, from x = 0, z = 50, looking 90 degrees round
        (0 looks east, into the alley's side of the street; 90 north along the avenue; 180 west; 270 south)
    cargo run --release -- look ../../places/outside.place out.png 0 50 90
        the game's picture alone (`BAKER_DOWN=400` looks down at the ground near by)
    cargo run --release -- pictures out.png "thing 173"
        every picture it paints of one thing (`sides` lists the names)
    cargo run --release -- far out.png
        the four pictures of what is too far off for a side of its own
    BAKER_SAYS=1 cargo run --release -- sides
        what everything comes apart into, and for each thing how much of it is flat

## Where the game and the film differ on purpose

- The film paints some things over what is nearer: an awning's canvas over its own hanging edge, a sign over the fire
  escape in front of it, a lit bar through its box. The game goes by what is in front.
- The film does not draw some things that are nearer than half a metre to a metre. The game does.
- Trees are pictures taken from twelve ways round; half way between two, one shows through the other for a moment.
- The film switches a traffic light's glow on as you step in front of the plane of its face. The game goes over from
  one picture to the next, so within about two degrees of that plane a faint glow shows from behind.

## Where things are

- `src/city.rs`: the stretch of street, worked out from the film's town
- `src/alley_list.rs`: everything in the alley, by hand
- `src/main.rs`: the alley's own boxes, where the door is, and the commands
- `src/walls.rs`, `src/unfold.rs`: how a wall or a thing is taken apart into flat sides
- `src/sheet.rs`: how sharp a side needs to be, from everywhere a player can stand
- `src/paint.rs`, `src/bake.rs`: painting the sides, working out what stands in a walker's way, and writing the file

A kept picture's name holds a mark of the shapes it was painted from, so a change to which shapes go on which sheet
paints it again by itself. If you change how the painter works (how a picture is lit, or lifted off the canvas), raise
the number `PAINTED` in `src/bake.rs`: otherwise the old picture is used again.
