# ProCraft Pocket: where it differs on purpose

ProCraft Pocket follows its reference phone app screen by screen. These are the places it
differs on purpose, in plain words.

## Look

- **Dark by default, with a light/dark switch.** Pocket starts in a dark interface. The switch is
  Actions › Prefs › Light interface, where the phone keeps it. Off (the default) is dark; on is the
  phone's own light look, as measured.
- **The dark colours are the tablet app's.** The dark interface takes ProCraft's own dark colours
  (the gallery, bars, panels, rows, glyphs and the blue) and lays them on the phone's layout. A test
  holds each dark colour to the tablet's value, so the two apps stay one family. The gallery's words
  (the wordmark, names, size and count lines), its thumbnails' rim and shadow and a swiped cell's
  menu are the phone's own dark gallery's, measured; so are the canvas's see-through side bar and its
  drag card, though what shows through them is not blurred as on the phone, the Colours sheet and
  the brush studio's page, side bar, line and words.
- **The system bars follow the interface.** On the light interface the status bar's icons and the
  bar of buttons at the foot (which the reference phone hasn't) turn dark on a light shade; on the
  dark one, light on dark.

## Panels and rows

- **A card's title row drags it too.** Pulled up, a tool's card (Animation Settings, Frame
  options, Crop & Resize, the Drawing Guide) goes up or down by its title's row as by its grabber;
  only the grabber was seen dragged.
- **Android's Back closes the innermost first.** A gradient stop's colours, the Drawing Guide's
  handle popover and its grid size keypad close before the tool under them does; so do the onion
  skin colours page (Settings stays), the layers' blend modes and a swiped layer or brush row, the
  harmony modes and the hex keypad (the colour sheet stays), the gradient editor (back to the
  library), the Shape/Grain editor (as Cancel; the studio stays) and Selection's and Transform's
  pages (back to their tools). On the gallery
  it closes an alert, a menu, Preview, the new-canvas sheet, a swiped artwork's buttons, Select
  and then an open stack; only with nothing open does it leave the app.
- **No face painting preset.** The new-canvas list has the standard presets and the screen's
  size; there is no face painting, so there is no preset for it.
- **No cloud storage row.** Prefs has no row for keeping brushes in a cloud; Pocket keeps them on
  the phone.
- **Help lists only what Pocket has.** Restore brush libraries, Community, Handbook and Advanced
  settings. There is no support chat and no store review row.
- **The native format is ProCraft's.** Share › Share Image lists ProCraft first, then the other
  formats.
- **The side bar's Pressure drag card's "+" does nothing.** Each brush's Pressure (per tool) starts
  where its file sets it (two stock Gouache brushes at 75%, as the phone's files), else at 100%,
  and is kept with the brush once moved; with the slider turned off in Prefs a finger paints at
  full pressure. The drag card's "+" is drawn but does nothing (it wasn't tried on the phone).
- **Sheets stand on a phone's back/home buttons.** Where a phone keeps a bar of buttons at its
  foot (three-button navigation), sheets, tool bars and cards stand on that bar as they would on
  the screen's foot, so none of their rows lie under the buttons; a full sheet still runs down to
  the foot, its rows kept above them. With gesture navigation they stand as measured.
- **One rule for wider phones.** How the phone app lays itself out on its own wider models was not
  seen, so Pocket uses one rule on every phone wider (or narrower) than the one measured: sheets,
  cards, bars, rows, tracks and segmented controls keep their measured margins and take the
  difference in width; buttons, glyphs, switches and tabs keep their size, and rows of them spread
  out to the same margins; what stands at the right keeps its distance from the right edge. Menus,
  alerts and the Copy & Paste panel keep their measured size, centred or anchored as measured, and
  a turned phone's cards keep their measured widths. In the brush library the brushes' column
  takes the extra width and the sets' column keeps its own. The colour disc, the Classic square and
  the Harmony wheel widen with the sheet until it is too short for them, then fit its height; the
  gallery's thumbnails grow with their cells, as on a turned phone.
- **Share library shows the Exporting card.** While the library's file is written (the whole
  library: about a minute on a phone), with Cancel, as the tablet app does. Rename library types
  the new name in the title's place. Deleting a brush asks in Pocket's own words.
- **Brush cursor stays black over dark paint.** The phone's 1-pt outline takes about 1 - (the paint
  under it)² of each channel, so it turns white over black. Pocket's outline is drawn by the
  interface over the canvas's own surface, which it can't read, so it stays near-black. Doing it
  the phone's way needs a new pass in the renderer (the brush's outline sent to it every frame and
  drawn over the picture with that blend), which is left for later.
- **Recolor does nothing yet.** A QuickMenu button can be set to any of the phone's 56 actions and
  each does its work, but Recolor: the phone's Recolor bar hasn't been measured. On a dark
  interface a menu's name typed in place is white (the phone's dark typing wasn't read).
- **Set Action's actions do what the tablet app's do where the phone's weren't watched.** Layer
  opacity opens the Layers sheet on the layer's opacity over its blend modes (the tablet drags it
  across the canvas); Eyedropper makes the next touch pick a colour under the held finger's ring;
  Previous color chooses the paint tool and closes the panels; Solo visibility says so in the
  message bar; Next and Previous frame stop at the ends; Onion skin turns them off and back to as
  many; QuickShape turns a held stroke's snapping off and on, kept for next time.
- **QuickMenu's list keeps one order.** A new menu goes at the top, as on the phone, and the list
  stays in that order; the phone sometimes showed the oldest first again on a new canvas.
- **Project canvas shows on any presenting display.** With it on, a connected display (a cable,
  a cast screen) shows the artwork alone, fitted on black, as long as the canvas is open.
- **The gallery's toolbar stands clear of a bar of buttons.** Where a phone keeps back/home buttons
  at its foot, the toolbar and the new-canvas button stand 8 pt above that bar, the sheets' gap,
  rather than right on it.

## Canvas tools

- **The interface always steps aside while painting.** The phone's Delays & Timers has only a delay
  for it, with no switch, so the tool cluster and the side bar fade out whenever a stroke would pass
  under them and come back after that delay. How the reference phone does this was not watched.
- **The time-lapse is kept as pictures.** Pocket records a picture of the canvas after each change,
  as the tablet does, and replays those. A time-lapse that came in as video inside an artwork file
  doesn't replay in Pocket yet, and Canvas information's video size is the pictures' size.
- **Crop & Resize's dark card is the tablet's.** It was measured in the light interface; in the
  dark one it takes the tablet's crop settings' colours.
- **A vanishing point's Select only closes its popover.** What Select does was not seen; Delete
  takes the point away and a grid's Reset puts its centre back in the middle, upright.
- **The grid size keypad stays its measured size on a wider phone,** in the middle of its panel.
- **A touch on the canvas closes the brush library, Layers, Colours and Actions,** and paints
  nothing, as on the tablet. What the reference phone does with such a touch was not watched. The
  tools' own sheets (Adjustments, Selection, Transform) stay open, since they work on the canvas.
- **Animation Assist's bar steps aside while Adjustments, Selection or Transform is open,** as it
  does for Crop & Resize and the Drawing Guide, so their cards don't lie over it and frames aren't
  changed under a tool at work. The reference phone wasn't watched with both open.
- **Selection's Save & Load lists each kept selection as a row:** its picture and "Selection N";
  a tap selects it again. Only the empty page was seen on the phone.

## Adjustments

- **The words under an adjustment's name are our own.** The bars and cards say to slide on the
  canvas, and Clone's bar says to hold the puck, in Pocket's own words.
- **A tap on the canvas opens no menu.** The phone has no Cancel; Done keeps the adjustment and a
  two-finger tap takes its changes back, as measured. The tablet's tap menu (Apply, Preview, Reset)
  is left out.
- **Curves' histogram stands at a height of our own.** The layer as it was when Curves opened is
  drawn along the graph's foot, red, green and blue in that order, as measured; how tall the phone
  draws it could not be told from one capture, so a value held by an even share of the layer stands
  a sixteenth of the graph, and the empty and full ends are left out. A tap on a point offers
  Delete in a menu (how the phone removes one was not seen).
- **Liquify's Amount is how much of what it did shows.** It is greyed until Liquify has changed
  something, as Reset is; the phone's Amount was only seen greyed.
- **Chromatic Aberration's Displace rows are the tablet's.** Only Perspective's rows (Transition,
  Fall off) were measured; Displace shows Blur and Transparency. Perspective's puck stays in the
  canvas's middle, where the fringes spread from: whether the phone's can be moved was not seen.
- **The pucks are our own.** Perspective Blur's and Chromatic Aberration's pucks are a pale disc
  with a dot, 45 across as measured; Directional's arrow is a plain line. Clone's is the measured
  ring, black or white by what lies under its middle.
- **A gradient's Duplicate goes just after it.** Add puts the new gradient first in the row, as
  measured; where Duplicate puts its copy, and whether the chosen one stays chosen, was not seen.
- **The dark adjustments take the cards' own colours.** Only the light interface was measured,
  but for Gradient Map (its dark library, editor and a stop's colours) and the bars (Clone's, as
  QuickShape's): those are the phone's own.

## Brush Studio

- **The Shape and Grain editors are our own.** Only their Source rows were measured. A tap on one
  opens an editor over the studio: its name with Cancel and Done, the picture, and Import a photo,
  Source Library and Invert. There is no Paste, file import or grain Auto repeat yet.
- **A plain brush can't be made dual yet.** The second brush place shows a dual brush's second part
  (a tap shows its pages); how the phone combines two brushes was not seen, so for a plain brush
  that place stays empty.
- **A tap on a middle node of the pressure curve takes it away.** How the phone removes a node was
  not seen; the ends always stay.
- **New reset point and Reset brush ask first.** As on the tablet. A brush with no maker shows
  "Made by ProCraft" and a plain disc for the picture. Its new name is kept when the studio closes
  with Done.

## New canvas

- **A custom canvas's background colour can't be changed yet.** The custom canvas editor's Canvas
  properties show the background's colour and its Background hidden switch; the colour picker the
  swatch opens on the phone wasn't measured, so the swatch only shows the colour.
- **Presets made in the editor follow the standard ones.** Done keeps the canvas as a preset at the
  end of the new-canvas list and opens it, as the tablet does; the phone's list wasn't watched after
  a Done.

## Reference and Time-lapse Replay

- **Face is shown but can't be chosen.** The Reference window lists Canvas, Image and Face as the
  phone does; Pocket has no face tracking, so Face is greyed out.
- **The window takes the canvas's shape.** Only a square canvas was measured (a 312-point square
  window); on another canvas the window keeps that width and takes the canvas's shape, within the
  shared core's least and most sizes.
- **The window's picture works as the tablet's.** A tap slides its bars away and back, two taps fit
  the picture, a held finger picks a colour from it, and fingers move and zoom it. None of this was
  watched on the phone. In the dark interface the window takes the tablet's colours.
- **Replay scrubs with a drag across.** As on the tablet, a drag across the screen moves through the
  replay; the phone's short test recording showed no scrub either way. The surround around the
  replay is the tablet's.

## Colours

- **History is not shown on a turned phone.** Only the upright sheet was measured.
- **Onion skin colors go into History as their sheet closes.** The phone added them without a
  stroke; when exactly was not seen. (A gradient stop's colour goes in as its popover opens, as
  measured.)

## Palettes

- **Palettes from a file, a photo or the camera go first too.** Only Create new palette was measured
  (at the top of the list, made active); New from file, New from photos and the camera do the same.
- **The camera takes one photo.** Create palette from camera opens the phone's camera app for one
  photo and makes a palette of its main colours; there is no live view with a capture button.
- **Cards view shows only the colours a palette holds.** An empty palette shows one grey square (a
  tap keeps the colour in use there). A colour's name is white over a dark swatch.
- **A held swatch's menu stands under it.** Only the first cell's menu was measured (40 in from the
  cell's left); the others keep to the screen, 16 in from its sides.
- **The dark Compact view takes the panels' own colours.** The dark Cards view, the alert and a
  renamed palette's placeholder are the phone's; on the light interface that placeholder is our own.
- **A palette's name ends with the keyboard's Done key.** The phone's keyboard shows a plain return
  arrow there; Android's keyboards label a one-line field's key Done. Either keeps the name.

## Layers

- **Rename types in the row.** The layer options' and a group's Rename turn the row's name into a
  text field with the keyboard; Done keeps it, an empty name keeps the old one.
- **A locked layer's swipe button reads Unlock.** Only an unlocked layer was swiped while measuring.
- **Rows move by holding and dragging.** As on the tablet: a row held then dragged lands between the
  rows it is let go over; held a moment over a group, it goes into it, and over a layer, both go into
  a new group.
- **Share sends the chosen layers as PNG files.** One file per layer (a group's layers each), handed
  to the app picked; the phone's own share flow for layers was not measured.
- **Delete doesn't ask first** in Layer Actions or a swiped row: it can be undone.
- **A closed group's miniature is drawn from its layers' names.** Small rows (a grey thumbnail, the
  name, N and the visibility box) stand in for the phone's picture of its rows.

## Share

- **Animated HEVC's Transparent background stays off.** Android's video encoders write no
  transparency, so the switch is there, greyed, and can't be turned on; an HEVC video always has
  its background.
- **The file goes to Android's share sheet** once the Exporting card is done, rather than a
  popover of the phone's own.
- **A turned phone's animated export screen keeps its settings at the right,** measured wide, with
  the preview fitted beside them. Upright, it is as measured.
- **The preview plays at the frame rate chosen,** so the slider shows what the file will do.
- **Export time-lapse video asks Full length or 30 Seconds in an alert,** as the tablet does; a tap
  beside it exports nothing. The video's frames are the phone's (the finished artwork wiped away
  from the left to the blank, then a frame a stroke), but the intro's picture keeps the canvas's
  own colours, not the phone's slightly duller ones. Its 2K and 4K sizes fit 16:9 frames of the
  tablet's long sides; only 1080p was measured.
- **Each animated format keeps its settings,** as its screen was last left, from one opening to the
  next and after the app restarts. Only the first opening starts from the artwork's own frame rate.

## Gallery

- **Share asks for the format in a menu.** The phone's gallery Share wasn't measured: a menu over
  the toolbar lists the still formats of Actions › Share (ProCraft, PSD, PDF, JPEG, PNG, TIFF), and
  each picked artwork goes as one file named after it, spaces as underscores.
- **Preview shows the gallery's picture of each artwork**, filling the screen; a swipe goes to the
  next, a tap closes it.
- **Import reads our packages, the other app's, layered PSDs and pictures.** Each file becomes an
  artwork at the gallery's start. What couldn't be read is told in a short note, without saying
  why (a PSD too big for the phone reads as one that couldn't be read).
- **Photo opens the picture as a new artwork** at once, as the tablet does.
- **A stack's cell isn't lifted to drag**, and within a stack nothing stacks (stacks never nest): a
  drop there only reorders. A swiped cell's Share asks for the format in the same menu as the toolbar's; a
  stack's shares its artworks. Android's Back leaves an open stack too.
- **The drag's timings are rounded.** Hovering tints after 0.7 s (a 0.5-s drop reordered, 1.5 s
  stacked) and a stack springs open at 1.2 s (seen at 1 to 1.5 s, frames 0.4 s apart). A drop
  outside every cell leaves the artwork where it was, unless it was carried into a stack that
  sprang open: then it goes last. The dropped card lands without the phone's grey fade of its labels.
- **The Deleting card shows at least 0.7 s** (it was seen 0.4 s after Delete), its disc solid blue
  as seen; it shows for every delete, from Select or a swiped cell. Select's tools are greyed with
  nothing picked in the gallery as well as within a stack (measured within a stack).
- **A stack's cards behind never hang below its top card's foot.** The phone's fanned cards were
  seen only behind cards as tall as the top one, all turned about one middle. Behind a top card
  much wider than tall, a taller card stands on the same foot instead, so it stays clear of the
  stack's name below.
- **The thumbnails' card grows with its box.** Its corner and shadow, measured round the phone's
  108-pt box, grow with the thumbnails' box as the box grows with its cell, the turned phone's
  taller box included.

## Text

- **Add text zooms every canvas the way a square one was seen.** On a square canvas the phone
  zooms out to 63% of the fitted size (246.7 of 390 points), centred, stands the new box with its
  middle 10.6 points above the canvas's top and keeps the zoom after the edit. Only the square was
  measured; Pocket does the same on a canvas of any shape.
- **The typefaces are the phone's own.** Edit style's Typeface list offers Android's font families
  (Sans Serif, Serif, Monospace and the rest) and the fonts added with Import, each name drawn in
  its own face. The styles beside them are ProCraft's (Thin to Black, each upright and slanted), the
  same on every device, so a text looks alike wherever it is opened.
- **The edit menu over the text is the app's own**: Edit style, Cut, Copy and Paste, with Select
  All on its second page.
- **Painting on a text layer asks in Pocket's own words,** with the phone's three choices: Cancel,
  Rasterize and Edit Text.
- **Opening another panel keeps the text and ends its edit.** Colours stays beside it: the letters
  chosen take the colour picked. Back puts the sheet away for the keyboard first, then ends the
  edit, kept.
