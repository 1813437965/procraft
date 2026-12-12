# ibisPaint brushes

A plugin for ProCraft and ToonCraft (one file, a version 2 plugin naming both in its manifest's
`apps`) that is a brush engine behind the `brush_engine` door (see the guide's "Brush engines of
its own"). Brushes are shared as pictures of QR codes; this plugin reads those pictures, draws the
brushes the way the app that made them draws them, has a brush studio of its own, and can save a
brush as a QR code picture again. It comes with the app, off.

## Trying it out

1. Turn it on: Prefs › Plugins in ProCraft, Settings › Plugins in ToonCraft.
2. Get a brush's QR code as a picture (PNG or JPEG). A screenshot or a photo works if the code is
   sharp and whole; several codes in one picture all come in.
3. In the brush library, tap **+**, import, and pick the picture. Each code becomes a brush, named
   as its code names it ("Untitled Brush" when it keeps its base brush's name).
4. Draw. To change a brush, open it in the brush studio: the plugin's own studio opens in place of
   the app's.
5. If something looks wrong, tell us: the picture you imported, what you drew, and a screenshot of
   the same stroke in the app the brush came from if you have one.

With the plugin off, ProCraft still reads the codes itself, on its own round brush: thickness,
opacity, spacing, pressure and its curves, tapered ends, jitter and colour jitter, and speed on
thickness. It says once per import when a brush uses something only the plugin draws (Watercolor,
Double, timed ends, opacity by speed, blur, particles, blend modes, pictures). ToonCraft reads the
codes only through the plugin.

A picture in which no code can be read says so ("No brush QR codes could be read in this picture").

## What it draws

- **Timed ends.** A stroke's start and end thin and fade over a time (Start and End Duration), not
  a length: at 100 %, the start reaches 90 % of its width in about 68 ms and the end in about 34 ms,
  at any speed; past 100 % they last longer (up to half a second at 500 %). Width eases in and out,
  opacity changes evenly over the same time. Above 100 % the ends swell (200 % is twice the width).
- **Spacing** as a share of each dab's width, counting a dab as at most 30 px across (Max spacing
  for 30 px) and at least 3 px (Spacing for less than 3 px) when those are on.
- **Thickness** as the stroke's width: the size slider's px across, as the app that made it measures it.
- **Anti-aliasing off**: whole-pixel sizes, each dab on the pixel grid, hard edges stepped by whole pixels (a blurred brush stays soft) and no line under a pixel thin, in ProCraft. ToonCraft draws them smooth for now.
- **Pressure** on thickness, opacity and blur, each through its curve when the curve is on.
- **Speed** on thickness, opacity and blur: above 0 a slow stroke is thinner or fainter and a fast one fuller, below 0 a fast one thinner. Speed is the hand's on the screen, from 500 to 2500 dp a second, smoothed and changing by at most 24000 dp a second each second; as plugins aren't told the zoom, it is read as on a 2048 px canvas fit to a 640 dp wide screen.
- **Jitter**: position (or only across the stroke), thickness, opacity, spacing, angle, and colour
  (hue, saturation, brightness) per dab, per stroke, per endpoint or per particle.
- **Particles** (scatter): dabs spread within the stroke's width, their size, how many and how far
  they lean in or out.
- **Double**: a body in the brush's own colour over an outline in the current colour, the shadow's
  size, angle and distance as the brush says.
- **Watercolor**: it picks up the colour under it (colour mix), dilutes what it passes over
  (wetness) and carries what it picked up (dragging).
- **Blend modes**, eraser and constant opacity.
- **Pictures**: a code names its pattern, texture and blur shape only by a digest of their pixels,
  so the pictures themselves don't come with it. Attach your own in the studio ("Pictures and
  sharing"); the studio says whether the picture is the one the code names. A picture with any clear
  pixel is read by its alpha, else dark is paint.

## The studio

Seven pages: Basics, Ends, Pressure and speed, Jitter, Particles, Type (Watercolor and Double),
and Pictures and sharing. Each slider and switch writes straight back into the brush's code, so a brush changed
here is still a code. **Save as a QR code picture** writes `<brush name>.png` into a folder you pick
once; it never writes over a file.

## How sure each part is

Measured on the app itself, with brushes exported one setting at a time and strokes captured at
known speeds: every setting's place in the code, the end ramps and their times, swelling, opacity
by speed at four speeds, Double's body and outline, and Watercolor at four settings.

Our own reading, not measured yet: how the texture combines with the dabs and its lower limit, how a
blur shape softens the tip, the exact shape of the pressure curves between their points, and
speed at other zooms.

## Where its knowledge comes from

The plugin's code is its own. What it does was learned by exporting brushes from the app with one
control changed at a time and reading which number moved, and by measuring strokes drawn with known
settings. No code, pictures or text of the app's are in it. QR codes are read with `rqrr` and
drawn with `qrcode`, codes packed with `miniz_oxide` and pictures' digests made with `md5`; the PNG
it saves is written here from the format's public specification.
