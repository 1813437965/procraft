package io.github.artcraftandroid.procraftpocket

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.paddingFromBaseline
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import kotlinx.coroutines.launch
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.input.pointer.pointerInput
import io.github.artcraftandroid.procraft.core.BrushLibraryInfo
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.SourceKind
import io.github.artcraftandroid.procraft.core.ThumbnailImage
import io.github.artcraftandroid.procraft.ui.PcIcons
import java.nio.ByteBuffer
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** A picture the core drew (RGBA, its alpha premultiplied) as Compose shows one. */
fun ThumbnailImage.toImageBitmap(): ImageBitmap? {
    if (width == 0u || height == 0u) return null
    val b = Bitmap.createBitmap(width.toInt(), height.toInt(), Bitmap.Config.ARGB_8888)
    b.copyPixelsFromBuffer(ByteBuffer.wrap(rgba))
    return b.asImageBitmap()
}

/**
 * The brush library, a sheet: half up, the libraries side by side as cards (the one in use edged
 * blue); full, one library's sets down the left and the chosen set's brushes beside them. A tap on
 * a brush picks it; on the picked one, the brush studio opens.
 */
@Composable
fun BrushLibrarySheet(vm: PocketViewModel, session: CanvasSession) {
    var detent by remember { mutableStateOf(Detent.Half) }
    val rev = vm.revision
    PocketSheet(detent, { detent = it }, { vm.open(null) }) {
        if (detent == Detent.Half) {
            val libraries = remember(rev) { session.brushLibraries() }
            SheetHeader("Brush Libraries", titleX = PocketSize.LibrariesTitleX) { RoundButton(PcIcons.Add, "Add") { session.newBrushLibrary(); vm.changed() } }
            val inUse = remember(rev) { session.currentBrush() }
            Row(
                Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = LibraryCardSize.Inset),
                horizontalArrangement = Arrangement.spacedBy(LibraryCardSize.Gap),
            ) {
                libraries.forEachIndexed { i, lib ->
                    LibraryCard(session, i, lib, if (lib.current) inUse.set.toInt() to inUse.index.toInt() else null) {
                        if (!lib.current) session.openBrushLibrary(i.toUInt())
                        vm.changed()
                        detent = Detent.Full
                    }
                }
            }
        } else {
            LibraryPage(vm, session, rev) { detent = Detent.Half }
        }
    }
}

/**
 * A library's card in the half sheet: a likeness of its page at 0.44 (shot 05), its name over its
 * sets down the left and one set's brushes beside them, each brush's sample stroke under its name
 * as its row on the page draws it. The library in use shows its brush's set, that set and the
 * brush lit, and is edged blue; another shows the first set a brush was chosen in, at its chosen
 * brush. Each column is scrolled to what it shows ([cardScroll]).
 */
@Composable
private fun LibraryCard(session: CanvasSession, place: Int, lib: BrushLibraryInfo, inUse: Pair<Int, Int>?, onTap: () -> Unit) {
    val c = LocalPocketColors.current
    val k = LibraryCardSize
    val shape = SmoothCornerShape(k.Corner)
    val shownSet = libraryCardSet(lib, inUse)
    val brushes = lib.sets.getOrNull(shownSet)?.brushes.orEmpty()
    val shownBrush = inUse?.takeIf { it.first == shownSet }?.second ?: lib.sets.getOrNull(shownSet)?.chosen?.toInt() ?: 0
    val seen = k.ColumnsBottom - k.ColumnsTop
    val setsFirst = k.SetTop - k.ColumnsTop
    val brushesFirst = k.BrushTop - k.ColumnsTop
    val setsScroll = cardScroll(shownSet, lib.sets.size, CARD_SETS_ABOVE, k.SetPitch, k.SetHeight, setsFirst, seen)
    val brushesScroll = cardScroll(shownBrush, brushes.size, CARD_BRUSHES_ABOVE, k.BrushPitch, k.BrushHeight, brushesFirst, seen)
    Box(
        // on the light interface the card is the sheet's own colour, as measured; on the dark one a row's
        Modifier.size(k.Width, k.Height).clip(shape).background(if (c.light) androidx.compose.ui.graphics.Color.Transparent else c.row).then(if (lib.current) Modifier.border(k.Edge, c.accent, shape) else Modifier)
            .clickable(onClick = onTap),
    ) {
        Text(
            lib.name, Modifier.offset(k.NameX, k.NameTop).width(k.Width - k.NameX * 2), color = c.title, fontSize = k.NameFont,
            lineHeight = k.NameFont, fontWeight = FontWeight.Bold, maxLines = 1,
        )
        // the columns seen between their top and the card's foot, only the rows in sight drawn
        Box(Modifier.offset(0.dp, k.ColumnsTop).size(k.Width, seen).clipToBounds()) {
            for (s in cardRowsSeen(lib.sets.size, k.SetPitch, k.SetHeight, setsFirst - setsScroll, seen)) {
                val set = lib.sets[s]
                val on = inUse != null && s == shownSet
                Row(
                    Modifier.offset(k.SetX, setsFirst - setsScroll + k.SetPitch * s).size(k.SetWidth, k.SetHeight)
                        .clip(SmoothCornerShape(k.SetCorner)).background(if (on) c.accent else c.pill),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.width(k.SetTextX)) {
                        PcIcons.SetIcons.getOrNull(set.icon.toInt())?.let {
                            Icon(it, null, Modifier.offset(k.SetIconCentre - k.SetIcon / 2).size(k.SetIcon), tint = if (on) c.onAccent else c.glyph)
                        }
                    }
                    Text(set.name, color = if (on) c.onAccent else c.rowText, fontSize = k.SetFont, lineHeight = k.SetFont, maxLines = 1)
                }
            }
            for (r in cardRowsSeen(brushes.size, k.BrushPitch, k.BrushHeight, brushesFirst - brushesScroll, seen)) {
                val b = brushes[r]
                val on = inUse != null && inUse.first == b.set.toInt() && inUse.second == b.index.toInt()
                key(b.set, b.index) {
                    CardBrushRow(session, place, b.set, b.index, b.name, on, Modifier.offset(k.BrushX, brushesFirst - brushesScroll + k.BrushPitch * r))
                }
            }
        }
    }
}

/**
 * How far a card's column stands scrolled to show row [index] of its [count] ([pitch] apart, each
 * [tall], the first [first] down the column at rest, [seen] of it in sight) with [above] rows over it:
 * never above the first row's rest, nor past the last's foot. As measured, a set has three over it
 * (the Gouache card's Pastels half under the top, where another card's first set rests) and a
 * brush one (Night Heron under Heartease).
 */
fun cardScroll(index: Int, count: Int, above: Int, pitch: Dp, tall: Dp, first: Dp, seen: Dp): Dp {
    val want = pitch * (index - above).coerceAtLeast(0)
    val most = (first + pitch * (count - 1) + tall - seen).coerceAtLeast(0.dp)
    return want.coerceAtMost(most)
}

/** The rows of [count] ([pitch] apart, each [tall], the first's top at [top]) seen in a column [seen] tall. */
fun cardRowsSeen(count: Int, pitch: Dp, tall: Dp, top: Dp, seen: Dp): List<Int> =
    (0 until count).filter { i -> (top + pitch * i).let { it + tall > 0.dp && it < seen } }

/** Rows a card's column shows over the set it shows, and over the brush. */
const val CARD_SETS_ABOVE = 3
const val CARD_BRUSHES_ABOVE = 1

/** Which set a library's card shows: the brush in use's ([inUse]) in the library in use, else the first a brush was chosen in. */
fun libraryCardSet(lib: BrushLibraryInfo, inUse: Pair<Int, Int>?): Int =
    inUse?.first?.takeIf { it in lib.sets.indices } ?: lib.sets.indexOfFirst { it.chosen != null }.coerceAtLeast(0)

/** A brush's row on a library's card: its page row's stroke and name at the card's scale. */
@Composable
private fun CardBrushRow(session: CanvasSession, place: Int, set: UInt, index: UInt, name: String, on: Boolean, modifier: Modifier) {
    val c = LocalPocketColors.current
    val k = LibraryCardSize
    val density = LocalDensity.current.density
    val wide = k.StrokeWide
    val pixels = Pair((wide.value * density).roundToInt().toUInt(), (k.StrokeTall.value * density).roundToInt().toUInt())
    val preview by produceState<ImageBitmap?>(null, place, set, index, pixels) {
        value = withContext(Dispatchers.IO) { session.brushLibraryPreview(place.toUInt(), set, index, pixels.first, pixels.second)?.toImageBitmap() }
    }
    Box(modifier.size(k.BrushWidth, k.BrushHeight).clip(SmoothCornerShape(k.BrushCorner)).background(if (on) c.accent else androidx.compose.ui.graphics.Color.Transparent)) {
        preview?.let {
            Image(it, name, Modifier.align(Alignment.Center).requiredSize(wide, k.StrokeTall), colorFilter = ColorFilter.tint(previewInk(c, on)))
        }
        NameChip(if (on) c.accent else if (c.light) c.sheet else c.row, k.ChipBottom, k.ChipPastName, k.ChipCorner) {
            Text(
                name, Modifier.padding(start = k.BrushNameX, top = k.BrushNameTop), color = if (on) c.onAccent else c.title,
                fontSize = k.BrushNameFont, lineHeight = k.BrushNameFont, fontWeight = FontWeight.Bold, maxLines = 1,
            )
        }
    }
}

/**
 * A library's card, as measured (shot 05; x and y from the card's top left): 177.3 x 205, 4 apart,
 * its corners eased arcs of 14.35, the first 8 in from the sheet, the one in use edged 3.8 blue;
 * its name 11 bold, its first stem's edge 13.3 in and its capitals' tops 15.2 down (by the ink's area, the S25's whole pixels the
 * nearest); the columns seen from 30 to 202 down: the sets' pills 64.5 x 23
 * from 8.7 in, 27.3 apart, the first 22 down (its top under the columns' top), an icon 10 across
 * centred 11.5 in and a 6.3 name from 20.7 in; the brushes' rows 85.5 x 27.7 from 82.5 in, 31.2
 * apart, the first 35.65 down (the page's rows at the pitch's scale, 0.433), its stroke's canvas 29
 * tall in its middle (the stroke's ends as measured), the name 5.7 bold with its ink 8.3 in from the
 * row and its capitals' tops 7 down. (The text's boxes placed from their ink on the S25.)
 */
object LibraryCardSize {
    val Inset = 8.dp
    val Gap = 4.dp
    val Width = 177.3.dp
    val Height = 205.dp
    val Edge = 3.8.dp
    val Corner = 14.35.dp
    val NameX = 12.6.dp
    val NameTop = 13.1.dp
    val NameFont = 11.sp
    val ColumnsTop = 30.dp
    val ColumnsBottom = 202.dp
    val SetX = 8.7.dp
    val SetTop = 22.dp
    val SetWidth = 64.5.dp
    val SetHeight = 23.dp
    val SetPitch = 27.33.dp
    val SetCorner = 5.4.dp
    val SetIcon = 10.dp
    val SetIconCentre = 11.5.dp
    val SetTextX = 20.4.dp
    val SetFont = 6.3.sp
    val BrushX = 82.5.dp
    val BrushTop = 35.65.dp
    val BrushWidth = 85.5.dp
    val BrushHeight = 27.7.dp
    val BrushPitch = 31.2.dp
    val BrushCorner = 5.3.dp
    val BrushNameX = 8.6.dp
    val BrushNameTop = 6.dp
    val BrushNameFont = 5.7.sp

    /** The stroke's canvas (1060 x 324), a little taller than the row (its empty top and foot clipped). */
    val StrokeTall = 29.dp
    val StrokeWide = (StrokeTall.value * 1060f / 324f).dp

    /** The name's tab: a page row's at 0.44. */
    val ChipBottom = 15.1.dp
    val ChipPastName = 5.dp
    val ChipCorner = 3.5.dp
}

/** The library's search field, as measured: a #CACACA magnifier 21.3 across 9.7 in, the word from 42 in, #BCBCBE. */
object BrushSearch {
    val GlyphX = 9.7.dp
    val Glyph = 21.3.dp
    val WordX = 42.dp
    val GlyphLight = Color(0xFFCACACA)
    val WordLight = Color(0xFFBCBCBE)
}

/** [items] whose names ([name]) hold [query], any case, in their order; all of them for a blank one. */
fun <T> searched(items: List<T>, query: String, name: (T) -> String): List<T> {
    val q = query.trim()
    return if (q.isEmpty()) items else items.filter { name(it).contains(q, ignoreCase = true) }
}

/** A magnifier [side] across: a ring at the top left and its handle to the bottom right. */
@Composable
private fun Magnifier(side: Dp, tint: Color) {
    Canvas(Modifier.size(side)) {
        val w = size.width * 0.1f
        val r = size.width * 0.34f
        val centre = Offset(r + w, r + w)
        drawCircle(tint, r, centre, style = Stroke(w))
        val d = r * 0.7071f + w / 2
        drawLine(tint, centre + Offset(d, d), Offset(size.width - w, size.height - w), w * 1.2f, cap = StrokeCap.Round)
    }
}

/**
 * One library, full height: its name and buttons, the search field, its sets and the set's brushes.
 * "…" opens its menu (every library: [showAll]); a brush row swiped left shows Share, Duplicate
 * and Delete.
 */
@Composable
private fun LibraryPage(vm: PocketViewModel, session: CanvasSession, rev: Int, showAll: () -> Unit) {
    val c = LocalPocketColors.current
    val libraries = remember(rev) { session.brushLibraries() }
    val sets = remember(rev) { session.brushLibrary() }
    val current = remember(rev) { session.currentBrush() }
    var shown by remember(rev) { mutableIntStateOf(current.set.toInt()) }
    var query by remember { mutableStateOf("") }
    var swiped by remember { mutableStateOf<Pair<UInt, UInt>?>(null) }
    var renaming by remember { mutableStateOf(false) }
    // Back: the name being typed is let go, a swiped row closes, then the sheet goes
    InnerBack(renaming || swiped != null, vm) { if (renaming) renaming = false else swiped = null }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val screenHeight = LocalConfiguration.current.screenHeightDp.dp
    val moreAt = remember { AnchorBox() }
    val inUse = libraries.indexOfFirst { it.current }
    val libraryName = libraries.getOrNull(inUse)?.name ?: "Brushes"
    if (renaming) {
        LibraryNameField(libraryName) { name ->
            renaming = false
            if (name != null && name.isNotBlank() && name.trim() != libraryName && inUse >= 0) {
                session.renameBrushLibrary(inUse.toUInt(), name.trim())
                vm.changed()
            }
        }
    } else {
        SheetHeader(libraryName, titleX = PocketSize.LibraryTitleX) {
            Box(Modifier.anchored(moreAt, density)) {
                RoundButton(PcIcons.More, "More", size = 44.dp) {
                    val at = moreAt.at ?: return@RoundButton
                    vm.menu = glassMenu(
                        libraryMenu(
                            showAll = showAll,
                            rename = { renaming = true },
                            share = { vm.exports.shareLibrary(session, libraryName) },
                        ),
                        at, screenHeight,
                    )
                }
            }
            RoundButton(PcIcons.Add, "Add", size = 44.dp) { session.newBrush(shown.toUInt()); vm.changed() }
        }
    }
    Row(
        Modifier.padding(horizontal = PocketSize.LibraryInset).fillMaxWidth().height(PocketSize.SearchHeight).clip(SmoothCornerShape(12.dp)).background(c.field),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val b = BrushSearch
        Spacer(Modifier.width(b.GlyphX))
        Magnifier(b.Glyph, if (c.light) b.GlyphLight else c.secondaryText)
        Spacer(Modifier.width(b.WordX - b.GlyphX - b.Glyph))
        Box(Modifier.weight(1f).padding(end = 12.dp), contentAlignment = Alignment.CenterStart) {
            if (query.isEmpty()) Text("Search", color = if (c.light) b.WordLight else c.secondaryText, fontSize = 17.sp, maxLines = 1)
            BasicTextField(
                query, { query = it }, Modifier.fillMaxWidth(), singleLine = true,
                textStyle = TextStyle(color = c.title, fontSize = 17.sp), cursorBrush = SolidColor(c.accent),
            )
        }
    }
    Spacer(Modifier.height(8.dp))
    // opened at the brush in use: its set and it in view, one row under the top
    val setsScroll = rememberScrollState(with(density) { libraryScroll(current.set.toInt(), PocketSize.SetPitch).roundToPx() })
    Row(Modifier.fillMaxSize()) {
        Column(Modifier.padding(start = PocketSize.LibraryInset).width(PocketSize.SetPillWidth).verticalScroll(setsScroll)) {
            sets.forEachIndexed { i, s ->
                val on = i == shown
                Row(
                    Modifier.padding(bottom = PocketSize.SetPitch - PocketSize.SetPillHeight).size(PocketSize.SetPillWidth, PocketSize.SetPillHeight)
                        .clip(SmoothCornerShape(12.dp)).background(if (on) c.accent else c.pill).clickable { shown = i; query = ""; swiped = null }.padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    PcIcons.SetIcons.getOrNull(s.icon.toInt())?.let { Icon(it, null, Modifier.size(22.dp), tint = if (on) c.onAccent else c.glyph) }
                    Spacer(Modifier.width(8.dp))
                    Text(s.name, color = if (on) c.onAccent else c.rowText, fontSize = 14.sp, maxLines = 1)
                }
            }
        }
        Spacer(Modifier.width(23.dp))
        // the brushes' column takes a wider phone's extra width, the sets' keeps its measured width
        val rowWidth = stretched(PocketSize.BrushRowWidth, LocalWidthExtra.current)
        val inUse = if (shown == current.set.toInt()) current.index.toInt() else 0
        val brushesScroll = key(shown) { rememberScrollState(with(density) { libraryScroll(inUse, PocketSize.BrushPitch).roundToPx() }) }
        Column(Modifier.width(rowWidth).verticalScroll(brushesScroll)) {
            // searching: every set's brushes whose names hold the words, in the library's order
            val listed = if (query.isBlank()) sets.getOrNull(shown)?.brushes.orEmpty() else searched(sets.flatMap { it.brushes }, query) { it.name }
            listed.forEach { b ->
                val on = b.set == current.set && b.index == current.index
                val place = b.set to b.index
                BrushRow(
                    session, b.set, b.index, b.name, on, rowWidth, open = swiped == place,
                    onOpen = { open -> swiped = brushSwiped(swiped, place, open) },
                    onAct = { i ->
                        swiped = null
                        when (i) {
                            0 -> scope.launch { if (!shareBrush(context, session, b.set, b.index, b.name)) vm.say(b.name, "couldn't be shared") }
                            1 -> {
                                session.duplicateBrush(b.set, b.index)
                                vm.changed()
                            }
                            else -> {
                                vm.alert = deleteBrushAlert {
                                    session.deleteBrush(b.set, b.index)
                                    vm.changed()
                                }
                            }
                        }
                    },
                ) {
                    // a tap with a row open only closes it
                    if (swiped != null) {
                        swiped = null
                    } else {
                        if (on) vm.open(Panel.Studio) else vm.selectBrush(b.set, b.index)
                        vm.changed()
                    }
                }
            }
        }
    }
}

/**
 * A brush's row: its sample stroke and name. Swiped left ([open]), its content slides away over
 * Share, Duplicate and Delete ([onAct]); [onOpen] says which way it was swiped.
 */
@Composable
private fun BrushRow(
    session: CanvasSession, set: UInt, index: UInt, name: String, on: Boolean, width: Dp,
    open: Boolean, onOpen: (Boolean) -> Unit, onAct: (Int) -> Unit, onTap: () -> Unit,
) {
    val c = LocalPocketColors.current
    val density = LocalDensity.current.density
    val shift by animateDpAsState(if (open) -width else 0.dp, label = "swipe")
    // the sample stroke's whole canvas as tall as the row, in the middle of it (BrushPreviewSize)
    val wide = BrushPreviewSize.Wide
    val tall = BrushPreviewSize.Tall
    val pixels = Pair((wide.value * density).roundToInt().toUInt(), (tall.value * density).roundToInt().toUInt())
    val preview by produceState<ImageBitmap?>(null, set, index, pixels) {
        value = withContext(Dispatchers.IO) { session.brushPreview(set, index, pixels.first, pixels.second)?.toImageBitmap() }
    }
    val change by rememberUpdatedState(onOpen)
    Box(
        Modifier.padding(bottom = PocketSize.BrushPitch - PocketSize.BrushRowHeight).size(width, PocketSize.BrushRowHeight).clipToBounds()
            .pointerInput(set, index) {
                var dx = 0f
                detectHorizontalDragGestures(
                    onDragStart = { dx = 0f },
                    onDragEnd = { brushSwipeEnd(dx, BrushSwipe.Opens.toPx())?.let(change) },
                ) { ch, d ->
                    ch.consume()
                    dx += d
                }
            },
    ) {
        if (open || shift != 0.dp) BrushSwipeButtons(width, PocketSize.BrushRowHeight, onAct)
        Box(
            Modifier.offset(x = shift).size(width, PocketSize.BrushRowHeight)
                .clip(SmoothCornerShape(12.dp)).background(if (on) c.accent else androidx.compose.ui.graphics.Color.Transparent).clickable(onClick = onTap),
        ) {
            preview?.let {
                Image(it, name, Modifier.align(Alignment.Center).requiredSize(wide, tall), colorFilter = ColorFilter.tint(previewInk(c, on)))
            }
            NameChip(if (on) c.accent else c.sheet, BrushPreviewSize.ChipBottom, BrushPreviewSize.ChipPastName, BrushPreviewSize.ChipCorner) {
                Text(
                    name, Modifier.padding(start = BrushPreviewSize.NameLeft, top = BrushPreviewSize.NameTop),
                    color = if (on) c.onAccent else c.title, fontSize = BrushPreviewSize.NameFont, fontWeight = FontWeight.Bold, maxLines = 1,
                )
            }
        }
    }
}

/** The library's name being typed in its title's place: Done keeps it ([onDone] with it), null if let go. */
@Composable
private fun LibraryNameField(name: String, onDone: (String?) -> Unit) {
    val c = LocalPocketColors.current
    var text by remember(name) { mutableStateOf(name) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    BasicTextField(
        text, { text = it },
        Modifier.fillMaxWidth().padding(start = PocketSize.LibraryTitleX, end = 16.dp, bottom = 8.dp).height(44.dp).focusRequester(focus),
        textStyle = TextStyle(color = c.title, fontSize = PocketSize.SheetTitleSize.value.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking), singleLine = true,
        cursorBrush = SolidColor(c.accent),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { onDone(text) }),
    )
}

/**
 * The light tab a brush row's name stands on: the row's own colour at [CHIP_ALPHA] over the stroke,
 * from the row's top left to [bottom] down and [pastName] beyond the name, its corner at the foot
 * rounded, so the stroke shows faintly under the name (shot 05b).
 */
@Composable
private fun NameChip(fill: androidx.compose.ui.graphics.Color, bottom: Dp, pastName: Dp, corner: Dp, name: @Composable () -> Unit) {
    Box(Modifier.height(bottom).background(fill.copy(alpha = CHIP_ALPHA), SmoothCornerShape(bottomEnd = corner)).padding(end = pastName)) { name() }
}

/** How much of the row's colour a name's tab lays over the stroke: Boronia's 25 under 251 read 150 (and 181 where lighter). */
const val CHIP_ALPHA = 0.6f

/**
 * A brush row's sample stroke and name, as measured (shot 05b, rows 199 x 64): the stroke's canvas
 * (1060 x 324, the stroke along 77% of it) drawn as tall as the row and in its middle, so the
 * stroke runs from 16 to 181 in (Gadsby 195.3 to 360 on a row from 179), the canvas's empty ends
 * overhanging the row by 5 a side (clipped); the name 13 bold over the stroke, its ink 19.7 in and
 * its tops 15.7 down ("Chocolate"): on the S25 the box's left and top give ink 0.4 further in and
 * 6.9 lower (the theme's 24-sp line around 13-sp letters).
 */
object BrushPreviewSize {
    val Tall = 64.dp
    val Wide = (64f * 1060f / 324f).dp
    val NameLeft = 19.3.dp
    val NameTop = 8.8.dp
    val NameFont = 13.sp

    /** The name's tab: to 34.3 down, 11.5 past the name's box (its ink ends 12 short of the tab's end), its foot's corner 8 round. */
    val ChipBottom = 34.3.dp
    val ChipPastName = 11.5.dp
    val ChipCorner = 8.dp
}

/**
 * The ink a sample stroke (drawn white) shows in: white on the chosen row's accent, black on the
 * light interface (as measured), the glyphs' grey on the dark one.
 */
fun previewInk(c: PocketColors, chosen: Boolean): androidx.compose.ui.graphics.Color = when {
    chosen -> c.onAccent
    c.light -> androidx.compose.ui.graphics.Color.Black
    else -> c.glyph
}

/** The studio's strokes as drawn (white) on the dark interface, black on the light one. */
fun studioInk(c: PocketColors): ColorFilter? = if (c.light) ColorFilter.tint(androidx.compose.ui.graphics.Color.Black) else null

/** How far a library column opens scrolled to show row [index] ([pitch] apart) one row under its top. */
fun libraryScroll(index: Int, pitch: Dp): Dp = pitch * (index - 1).coerceAtLeast(0)

/** Which of the studio's two brush places is marked: the part the pages show (a plain brush's first). */
fun studioPlaceMarked(place: Int, dual: Boolean, second: Boolean): Boolean = if (dual) (place == 1) == second else place == 0

/** A part's picture in its place, three pixels a point. */
private const val PART_PX_WIDTH = 132u
private const val PART_PX_HEIGHT = 183u

/** A control of the brush studio's settings pane, read from and given to the core by its key. */
sealed class StudioRow {
    class Slider(val key: String, val label: String, val shown: Shown = Shown.Percent) : StudioRow()
    class Toggle(val key: String, val label: String) : StudioRow()
    class Choice(val key: String, val options: List<String>) : StudioRow()
    class Label(val label: String) : StudioRow()
    class Button(val label: String, val act: (CanvasSession) -> Unit) : StudioRow()

    /** The pressure curve, drawn and edited in place. */
    object Curve : StudioRow()

    /** A Shape or Grain source: its picture, opening its editor. */
    class Source(val label: String, val kind: SourceKind) : StudioRow()

    /** Kinds side by side (a glyph and a name each), chosen by their place. */
    class Kinds(val key: String, val options: List<Pair<ImageVector, String>>) : StudioRow()

    /** The taper bar: the stroke's two ends narrowing to points, a handle on each end's line; [link] moves them together. */
    class TaperBar(val start: String, val end: String, val link: String) : StudioRow()

    /** About this brush: its name, the maker's card, a new reset point and Reset brush. */
    object About : StudioRow()
}

/**
 * The taper bar as measured: a box 252 × 72 (wider on a wider phone) 7 in from the pane's column,
 * 0.7 under its row's top (the row 72.7), corners 6; the band 14 tall along its middle narrowing
 * from each end's line to a point at the box's end; the lines 1.7 wide, the box's height; a handle
 * on each, a white disc 13.3 round a blue dot 7.7. Each end's line runs from 5 in to the middle.
 */
object TaperSize {
    val X = 7.dp
    val Top = 0.7.dp
    val Width = 252.dp
    val Height = 72.dp
    val Row = 72.7.dp
    val Corner = 6.dp
    val Band = 14.dp
    val Line = 1.7.dp
    val Handle = 13.3.dp
    val Dot = 7.7.dp
    val Inset = 5.dp
}

/** Where an end's line stands from its own end of a [width]-wide box, for its taper (0..1): 5 in at 0, the middle at 1. */
fun taperLineFromEnd(taper: Float, width: Dp = TaperSize.Width): Dp = TaperSize.Inset + (width / 2 - TaperSize.Inset) * taper.coerceIn(0f, 1f)

/** The taper a line [fromEnd] in from its own end of a [width]-wide box sets. */
fun taperAt(fromEnd: Dp, width: Dp = TaperSize.Width): Float = ((fromEnd - TaperSize.Inset) / (width / 2 - TaperSize.Inset)).coerceIn(0f, 1f)

/**
 * About this brush as measured, from the page's top (the name field 274 × 61 at the column, its
 * name bold 20.5 on a baseline 37.7 down): the maker's card 8 before the column, 282 × 290 (wider on
 * a wider phone), 73.3 down, corners 16: the picture 96 across centred 27.4 under its top, "Made
 * by" (22) on a baseline 164.4 down, the signature in a box 282 × 86 189.7 down; 29.4 under the card
 * Create new reset point (38.7 tall), 15.3 under that Reset brush (64.7 with the last reset point's
 * line); their words 17 at 15 in.
 */
object AboutSize {
    val NameWidth = 274.dp
    val NameHeight = 61.dp
    val NameBaseline = 37.7.dp
    val CardX = (-8).dp
    val CardTop = 73.3.dp
    val CardWidth = 282.dp
    val CardHeight = 290.dp
    val CardCorner = 16.dp
    val Picture = 96.dp
    val PictureTop = 27.4.dp
    val MadeByBaseline = 164.4.dp
    val SignatureTop = 189.7.dp
    val SignatureHeight = 86.dp
    val SignatureInk = 20.3.dp
    val CardToButtons = 29.4.dp
    val NewPoint = 38.7.dp
    val ButtonGap = 15.3.dp
    val ResetTall = 64.7.dp
    val ButtonCorner = 10.dp
    val WordsX = 15.dp
}

/** The taper bar on the dark interface, as measured (st3): its box darker than the page, the band dark grey, the lines light grey, the handles' dots blue. */
object TaperDark {
    val Fill = Color(0xFF1B1B1B)
    /** The band: #3A3A3A-#3C3C3C as read. */
    val Band = Color(0xFF3B3B3B)
    val Line = Color(0xFFA8A8A8)
    val Dot = Color(0xFF0075FD)
}

/**
 * About this brush on the dark interface, as measured (st4): the name grey and bold; the maker's
 * card dark grey with the picture on a near-black disc, "Made by" and the signature light; the two
 * buttons a little darker than the card, their words light.
 */
object AboutDark {
    val Name = Color(0xFFAAAAAA)
    val Card = Color(0xFF2C2C2C)
    /** The picture's disc: #222425-#242424 as read. */
    val Picture = Color(0xFF232424)
    val MadeBy = Color(0xFFC0C0C0)
    val Signature = Color(0xFFC9C9C9)
    /** Create new reset point and Reset brush: #282828-#2C2C2C as read. */
    val Button = Color(0xFF2A2A2A)
    val ButtonInk = Color(0xFFC0C0C0)
}

/**
 * How a studio slider's value reads. [Both] runs both ways from 0% in its middle (-100% to Max), as
 * do [Follow] (Max reads as following the stroke) and [Grade] (Max reads as smooth).
 */
enum class Shown { Percent, Both, Follow, Grade, Count, Size, Tip, Movement, Zoom, Charge }

/** Whether a slider shown as [shown] runs both ways (-1..1), filled from its middle. */
fun studioBothWays(shown: Shown): Boolean = shown == Shown.Both || shown == Shown.Follow || shown == Shown.Grade

/** A studio slider's value [v] (0..1) as it reads: a percentage between None and Max, or the setting's own words at its ends. */
fun studioText(v: Float, shown: Shown): String {
    val between = "${(v * 100f).roundToInt().coerceIn(1, 99)}%"
    val belowTop = "${(v * 100f).roundToInt().coerceAtMost(99)}%"
    return when (shown) {
        Shown.Percent -> percentText(v)
        Shown.Both -> if (v >= 1f) "Max" else belowTop
        Shown.Follow -> if (v >= 1f) "Follow stroke" else belowTop
        Shown.Grade -> if (v >= 1f) "Smooth" else belowTop
        Shown.Count -> "${1 + (v * 15f).roundToInt()}"
        Shown.Tip -> if (v <= 0f) "Sharp" else if (v >= 1f) "Blunt" else between
        Shown.Movement -> if (v <= 0f) "Stamp" else if (v >= 1f) "Rolling" else between
        Shown.Zoom -> if (v <= 0f) "Follow size" else if (v >= 1f) "Cropped" else between
        Shown.Charge -> if (v <= 0f) "Disabled" else if (v >= 1f) "Max" else between
        // up to 16 times the brush's own size, on a curve
        Shown.Size -> {
            val size = 16f * v.coerceIn(0f, 1f).toDouble().pow(2.2).toFloat()
            if (v >= 1f) "Max" else if (size <= 0f) "None" else "${(size * 100f).roundToInt()}%"
        }
    }
}

class StudioSection(val title: String?, val rows: List<StudioRow>)

class StudioPage(val name: String, val sections: List<StudioSection>)

private fun sl(key: String, label: String, shown: Shown = Shown.Percent) = StudioRow.Slider(key, label, shown)

/** The phone's brush studio pages, in order, with what each lists (the core's setting keys). */
val POCKET_STUDIO: List<StudioPage> = listOf(
    StudioPage("Stroke path", listOf(StudioSection("Stroke properties", listOf(
        sl("spacing", "Spacing"), sl("spacing_jitter", "Spacing Jitter"), sl("jitter_lateral", "Jitter Lateral"),
        sl("jitter_linear", "Jitter Linear"), sl("falloff", "Fall off"),
    )))),
    StudioPage("Stabilization", listOf(
        StudioSection("StreamLine", listOf(sl("streamline", "Amount"), sl("streamline_pressure", "Pressure"))),
        StudioSection("Stabilization", listOf(sl("stabilization", "Amount"))),
        StudioSection("Motion filtering", listOf(sl("motion_filtering", "Amount"), sl("motion_expression", "Expression"))),
    )),
    StudioPage("Taper", listOf(StudioSection("Pressure taper", listOf(
        StudioRow.TaperBar("pen_taper_start", "pen_taper_end", "pen_taper_link"), StudioRow.Toggle("pen_taper_link", "Link tip sizes"), sl("pen_taper_size", "Size"), sl("pen_taper_opacity", "Opacity"),
        sl("pen_taper_pressure", "Pressure"), sl("pen_taper_tip", "Tip", Shown.Tip),
    )))),
    StudioPage("Shape", listOf(
        StudioSection(null, listOf(StudioRow.Source("Shape Source", SourceKind.SHAPE))),
        StudioSection("Touch properties", listOf(sl("shape_rotation", "Rotation", Shown.Follow))),
        StudioSection("Shape properties", listOf(sl("scatter", "Scatter"), sl("count", "Count", Shown.Count), sl("count_jitter", "Count jitter"))),
    )),
    StudioPage("Grain", listOf(
        StudioSection(null, listOf(StudioRow.Source("Grain Source", SourceKind.GRAIN))),
        StudioSection("Grain behavior", listOf(
            StudioRow.Kinds(GRAIN_BEHAVIOR, listOf(PcIcons.GrainMoving to "Moving", PcIcons.GrainTexturized to "Texturized")),
            sl("grain_movement", "Movement", Shown.Movement), sl("grain_scale", "Scale"), sl("grain_zoom", "Zoom", Shown.Zoom), sl("grain_rotation", "Rotation", Shown.Follow),
        )),
    )),
    StudioPage("Rendering", listOf(
        StudioSection("Rendering mode", listOf(StudioRow.Choice("rendering_mode", listOf("Light Glaze", "Uniformed Glaze", "Intense Glaze", "Heavy Glaze", "Uniform Blending", "Intense Blending")))),
        StudioSection("Blending", listOf(sl("flow", "Flow"))),
    )),
    StudioPage("Wet Mix", listOf(StudioSection("Wet mix", listOf(
        sl("wet_dilution", "Dilution"), sl("wet_charge", "Charge", Shown.Charge), sl("wet_attack", "Attack"), sl("wet_pull", "Pull"), sl("wet_grade", "Grade", Shown.Grade), sl("wet_blur", "Blur"),
    )))),
    StudioPage("Color dynamics", listOf("stamp" to "Stamp color jitter", "stroke" to "Stroke color jitter").map { (p, title) ->
        StudioSection(title, listOf(sl("${p}_hue", "Hue"), sl("${p}_saturation", "Saturation"), sl("${p}_lightness", "Lightness"), sl("${p}_darkness", "Darkness"), sl("${p}_secondary", "Secondary color")))
    }),
    StudioPage("Dynamics", listOf(
        StudioSection("Speed", listOf(sl("speed_size", "Size", Shown.Both), sl("speed_opacity", "Opacity", Shown.Both), sl("speed_spacing", "Spacing"))),
        StudioSection("Jitter", listOf(sl("jitter_size", "Size"), sl("jitter_opacity", "Opacity"))),
    )),
    StudioPage("Pressure", listOf(StudioSection("Pressure", listOf(
        StudioRow.Curve, sl("pressure_size", "Size", Shown.Both), sl("pressure_flow", "Opacity"), sl("pressure_opacity", "Flow", Shown.Both), sl("pressure_bleed", "Bleed"),
    )))),
    StudioPage("Properties", listOf(
        StudioSection("Brush properties", listOf(StudioRow.Toggle("orient_to_screen", "Orient to screen"), sl("smudge_pull", "Smudge Pull"))),
        StudioSection("Brush behavior", listOf(sl("max_size", "Maximum size", Shown.Size), sl("min_size", "Minimum size"), sl("max_opacity", "Maximum opacity"))),
    )),
    StudioPage("Preview", listOf(StudioSection("Preview properties", listOf(
        StudioRow.Toggle("preview_stamp", "Use stamp preview"), sl("preview_size", "Size"), sl("preview_pressure_min", "Pressure Minimum"),
        sl("preview_pressure_scale", "Pressure Scale"),
    )))),
    StudioPage("About this brush", listOf(StudioSection(null, listOf(StudioRow.About)))),
)

private val STUDIO_ICONS = listOf(
    PcIcons.StudioStroke, PcIcons.StudioStabilize, PcIcons.StudioTaper, PcIcons.StudioShape, PcIcons.StudioGrain, PcIcons.StudioRendering,
    PcIcons.StudioWet, PcIcons.StudioColor, PcIcons.StudioDynamics, PcIcons.PenPressure, PcIcons.StudioProperties, PcIcons.StudioPreview, PcIcons.StudioAbout,
)

/** Every key the studio's pages read. */
val POCKET_STUDIO_KEYS: List<String> = POCKET_STUDIO.flatMap { p -> p.sections.flatMap { it.rows } }.mapNotNull {
    when (it) {
        is StudioRow.Slider -> it.key
        is StudioRow.Toggle -> it.key
        is StudioRow.Choice -> it.key
        is StudioRow.Kinds -> it.key
        else -> null
    }
} + POCKET_STUDIO.flatMap { p -> p.sections.flatMap { it.rows } }.filterIsInstance<StudioRow.TaperBar>().flatMap { listOf(it.start, it.end) }

/** The Grain page's Moving (0) | Texturized (1). */
const val GRAIN_BEHAVIOR = "grain_behavior"

/**
 * The brush studio, the whole screen: the drawing pad above with Cancel and Done at its top
 * right, the pages' icons down the left, the chosen page's settings below the pad.
 */
@Composable
fun BrushStudio(vm: PocketViewModel, session: CanvasSession) {
    val c = LocalPocketColors.current
    val name = remember { session.studioBegin() }
    // About's name field: the brush is renamed so as the studio closes with Done
    val typedName = remember { mutableStateOf(name) }
    var page by remember { mutableIntStateOf(0) }
    var tick by remember { mutableIntStateOf(0) }
    var closed by remember { mutableStateOf(false) }
    // the Shape or Grain editor open over the studio
    var editing by remember { mutableStateOf<SourceKind?>(null) }
    // a dual brush: which of its parts the pages show
    val dual = remember { session.studioIsDual() }
    var second by remember { mutableStateOf(session.studioShowsSecond()) }
    DisposableEffect(Unit) { onDispose { if (!closed) session.studioEnd(true) } }
    val values = remember(tick) { POCKET_STUDIO_KEYS.zip(session.studioSettings(POCKET_STUDIO_KEYS)).toMap() }
    fun close(keep: Boolean) {
        closed = true
        session.studioEnd(keep)
        val renamed = typedName.value.trim()
        if (keep && renamed.isNotEmpty() && renamed != name.trim()) {
            val b = session.currentBrush()
            session.renameBrush(b.set, b.index, renamed)
        }
        vm.open(null)
        vm.changed()
    }
    val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val s = studioColors()
    BoxWithConstraints(Modifier.fillMaxSize().background(s.page).clickable(enabled = false) {}) {
        // the side bar the brush places and the pages' icons stand on
        Box(Modifier.width(PocketSize.StudioPaneX).fillMaxHeight().background(s.sidebar))
        val pad by produceState<ImageBitmap?>(null, tick, maxWidth) {
            value = withContext(Dispatchers.IO) { session.studioPreview(720u, 640u)?.toImageBitmap() }
        }
        pad?.let { Image(it, name, Modifier.offset(PocketSize.StudioPaneX, top).size(maxWidth - PocketSize.StudioPaneX, PocketSize.StudioPaneTop - top - 8.dp), colorFilter = studioInk(c)) }
        Row(Modifier.align(Alignment.TopEnd).padding(top = top, end = 24.dp), verticalAlignment = Alignment.CenterVertically) {
            // Drawing Pad at 216 and Cancel at 268 (41 × 40 each), Done at 322 on a 390-pt screen
            Row(
                Modifier.padding(top = 2.dp).height(40.dp).clip(CircleShape).background(c.capsule).padding(horizontal = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(11.dp), verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.size(41.dp, 40.dp), contentAlignment = Alignment.Center) { Icon(PcIcons.StudioPad, "Drawing Pad", Modifier.size(24.dp), tint = c.glyph) }
                Box(Modifier.size(41.dp, 40.dp).clickable { close(false) }, contentAlignment = Alignment.Center) { Icon(PcIcons.Cross, "Cancel", Modifier.size(20.dp), tint = c.glyph) }
            }
            Spacer(Modifier.width(9.dp))
            RoundButton(PcIcons.Tick, "Done", size = PocketSize.StudioDone, fill = c.accent, tint = c.onAccent) { close(true) }
        }
        // the brush's two places above the pages (44 × 61 at 46 and 110): a dual brush's parts, the
        // one the pages show marked at its left, a tap showing the other; a plain brush fills the first
        for ((i, y) in listOf(PocketSize.StudioPrimaryTop, PocketSize.StudioSecondaryTop).withIndex()) {
            val part by produceState<ImageBitmap?>(null, tick, dual) {
                value = if (dual) withContext(Dispatchers.IO) { session.studioPartPreview(i == 1, PART_PX_WIDTH, PART_PX_HEIGHT)?.toImageBitmap() } else null
            }
            val marked = studioPlaceMarked(i, dual, second)
            Box(
                Modifier.offset(PocketSize.StudioRailX, top + y).size(PocketSize.StudioBrushWidth, PocketSize.StudioBrushHeight).clip(SmoothCornerShape(8.dp))
                    .background(if (i == 0 || dual) c.row else c.row.copy(alpha = 0.5f)).clickable(enabled = dual) {
                        session.studioShowSecond(i == 1)
                        second = session.studioShowsSecond()
                        tick++
                    },
            ) {
                (if (dual) part else if (i == 0) pad else null)?.let { Image(it, name, Modifier.fillMaxSize(), colorFilter = studioInk(c)) }
                if (marked) Box(Modifier.size(PocketSize.StudioIndicator, PocketSize.StudioBrushHeight).background(c.accent))
            }
        }
        Column(Modifier.offset(PocketSize.StudioRailX, top + PocketSize.StudioRailTop).fillMaxHeight().verticalScroll(rememberScrollState())) {
            STUDIO_ICONS.forEachIndexed { i, icon ->
                Box(Modifier.padding(bottom = PocketSize.StudioRailPitch - 45.dp).size(PocketSize.StudioRailCell, 45.dp).clickable { page = i }, contentAlignment = Alignment.Center) {
                    if (i == page) Box(Modifier.size(44.dp).clip(CircleShape).background(c.accent))
                    Icon(icon, POCKET_STUDIO[i].name, Modifier.size(34.dp), tint = if (i == page) c.onAccent else s.icon)
                }
            }
        }
        Column(
            Modifier.offset(PocketSize.StudioPaneX, PocketSize.StudioPaneTop).width(maxWidth - PocketSize.StudioPaneX).fillMaxHeight()
                .verticalScroll(rememberScrollState()).padding(start = PocketSize.StudioSectionX, top = StudioPageSize.Top, bottom = 40.dp),
        ) {
            for (section in POCKET_STUDIO[page].sections) {
                section.title?.let {
                    Box(Modifier.height(StudioPageSize.Head)) {
                        Text(it, Modifier.paddingFromBaseline(top = StudioPageSize.TitleBaseline), color = s.title, fontSize = 20.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
                    }
                }
                section.rows.forEachIndexed { i, row ->
                    if (i > 0) Spacer(Modifier.height(StudioPageSize.Spacing))
                    StudioControl(vm, row, values, session, tick, typedName, { editing = it }) { tick++ }
                }
                Spacer(Modifier.height(StudioPageSize.Foot))
            }
        }
        // the line under the drawing pad, over the pages as they scroll
        Box(Modifier.offset(PocketSize.StudioPaneX, StudioDividerTop).width(maxWidth - PocketSize.StudioPaneX).height(1.dp).background(s.divider))
        editing?.let { kind -> SourceEditor(session, kind) { kept -> editing = null; if (kept) tick++ } }
    }
}

@Composable
private fun StudioControl(vm: PocketViewModel, row: StudioRow, values: Map<String, Float>, session: CanvasSession, tick: Int, typedName: androidx.compose.runtime.MutableState<String>, edit: (SourceKind) -> Unit, changed: () -> Unit) {
    val c = LocalPocketColors.current
    when (row) {
        is StudioRow.Slider -> {
            val v = values[row.key] ?: 0f
            StudioSlider(row.label, v, studioText(v, row.shown), studioBothWays(row.shown)) { session.setStudioSetting(row.key, it); changed() }
        }
        is StudioRow.Kinds -> StudioKinds(row.options, kotlin.math.round(values[row.key] ?: 0f).toInt()) { session.setStudioSetting(row.key, it.toFloat()); changed() }
        // its name and switch centred 9 under its top, standing over it
        is StudioRow.Toggle -> Box(Modifier.height(StudioPageSize.ToggleRow)) {
            Row(
                Modifier.offset(y = StudioPageSize.ToggleMiddle - PocketSize.RowHeight / 2).width(stretched(PocketSize.StudioToggleWidth, LocalWidthExtra.current)).height(PocketSize.RowHeight),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(row.label, Modifier.weight(1f), color = studioColors().switchName, fontSize = 15.sp)
                PocketSwitch((values[row.key] ?: 0f) >= 0.5f) { session.setStudioSetting(row.key, if (it) 1f else 0f); changed() }
            }
        }
        is StudioRow.Choice -> Column {
            val chosen = kotlin.math.round(values[row.key] ?: 0f).toInt()
            row.options.forEachIndexed { i, o ->
                Row(Modifier.width(stretched(PocketSize.StudioRowWidth, LocalWidthExtra.current)).height(StudioPageSize.ChoiceRow).clickable { session.setStudioSetting(row.key, i.toFloat()); changed() }, verticalAlignment = Alignment.CenterVertically) {
                    Text(o, Modifier.weight(1f).padding(start = StudioPageSize.ChoiceX), color = if (i == chosen) c.accent else c.rowText, fontSize = 15.sp)
                    if (i == chosen) Icon(PcIcons.Tick, null, Modifier.size(20.dp), tint = c.accent)
                }
            }
        }
        StudioRow.Curve -> PressureCurveRow(session, tick, changed)
        is StudioRow.Source -> SourceRow(session, row.kind, row.label, tick) { edit(row.kind) }
        is StudioRow.Label -> Text(row.label, Modifier.height(PocketSize.RowHeight).padding(top = 12.dp), color = c.title, fontSize = 17.sp, fontWeight = FontWeight.Bold)
        is StudioRow.TaperBar -> {
            val linked = (values[row.link] ?: 0f) >= 0.5f
            TaperBarRow(values[row.start] ?: 0f, values[row.end] ?: 0f) { start, v ->
                if (start || linked) session.setStudioSetting(row.start, v)
                if (!start || linked) session.setStudioSetting(row.end, v)
                changed()
            }
        }
        StudioRow.About -> AboutBrush(vm, session, tick, typedName, changed)
        is StudioRow.Button -> Text(
            row.label, Modifier.width(stretched(PocketSize.StudioRowWidth, LocalWidthExtra.current)).height(PocketSize.RowHeight).clickable { row.act(session); changed() }.padding(top = 12.dp),
            color = c.accent, fontSize = 17.sp,
        )
    }
}

/**
 * The taper bar: the band narrowing from each end's line to a point at the box's end, a handle on
 * each line. A drag takes the nearer handle once past the touch slop ([onChange]: the start's end
 * or not, its taper); linked, the other mirrors it. No bubble while dragging.
 */
@Composable
private fun TaperBarRow(start: Float, end: Float, onChange: (Boolean, Float) -> Unit) {
    val c = LocalPocketColors.current
    val t = TaperSize
    val width = stretched(t.Width, LocalWidthExtra.current)
    val now by androidx.compose.runtime.rememberUpdatedState(start to end)
    val change by androidx.compose.runtime.rememberUpdatedState(onChange)
    val box = if (c.light) androidx.compose.ui.graphics.Color(0xFFEAEAEA) else TaperDark.Fill
    val band = if (c.light) androidx.compose.ui.graphics.Color(0xFFA3A3A3) else TaperDark.Band
    val line = if (c.light) androidx.compose.ui.graphics.Color(0xFF787978) else TaperDark.Line
    val dot = if (c.light) c.accent else TaperDark.Dot
    Box(Modifier.height(t.Row)) {
        androidx.compose.foundation.Canvas(
            Modifier.offset(t.X, t.Top).size(width, t.Height).pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    val (s0, e0) = now
                    val w = size.width.toFloat()
                    val startX = taperLineFromEnd(s0, width).toPx()
                    val endX = w - taperLineFromEnd(e0, width).toPx()
                    val grabStart = kotlin.math.abs(down.position.x - startX) <= kotlin.math.abs(down.position.x - endX)
                    val slop = viewConfiguration.touchSlop
                    var past = false
                    while (true) {
                        val ev = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                        if (!ev.pressed) break
                        val d = ev.position.x - down.position.x
                        if (!past && kotlin.math.abs(d) > slop) past = true
                        if (past) {
                            val moved = d - kotlin.math.sign(d) * slop
                            val x = if (grabStart) startX + moved else w - (endX + moved)
                            change(grabStart, taperAt(x.toDp(), width))
                            ev.consume()
                        }
                    }
                }
            },
        ) {
            val w = size.width
            val h = size.height
            val mid = h / 2f
            drawRoundRect(box, cornerRadius = androidx.compose.ui.geometry.CornerRadius(t.Corner.toPx()))
            val sx = taperLineFromEnd(start, width).toPx()
            val ex = w - taperLineFromEnd(end, width).toPx()
            val half = t.Band.toPx() / 2f
            val path = androidx.compose.ui.graphics.Path().apply {
                moveTo(0f, mid); lineTo(sx, mid - half); lineTo(ex, mid - half); lineTo(w, mid); lineTo(ex, mid + half); lineTo(sx, mid + half); close()
            }
            drawPath(path, band)
            for (x in listOf(sx, ex)) {
                drawRect(line, androidx.compose.ui.geometry.Offset(x - t.Line.toPx() / 2f, 0f), androidx.compose.ui.geometry.Size(t.Line.toPx(), h))
                drawCircle(androidx.compose.ui.graphics.Color.White, t.Handle.toPx() / 2f, androidx.compose.ui.geometry.Offset(x, mid))
                drawCircle(dot, t.Dot.toPx() / 2f, androidx.compose.ui.geometry.Offset(x, mid))
            }
        }
    }
}

/**
 * About this brush: the name field, the maker's card (picture, "Made by", signature), then Create
 * new reset point and Reset brush with when the reset point was made; each asks first.
 */
@Composable
private fun AboutBrush(vm: PocketViewModel, session: CanvasSession, tick: Int, typedName: androidx.compose.runtime.MutableState<String>, changed: () -> Unit) {
    val c = LocalPocketColors.current
    val a = AboutSize
    val extra = LocalWidthExtra.current
    val about = remember(tick) { session.studioAbout() }
    val picture = remember(about.picture) { about.picture?.let { android.graphics.BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() } }
    val signature = remember(about.signature) { about.signature?.let { android.graphics.BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() } }
    val card = if (c.light) androidx.compose.ui.graphics.Color(0xFFE3E3E3) else AboutDark.Card
    val button = if (c.light) card else AboutDark.Button
    val ink = if (c.light) androidx.compose.ui.graphics.Color.Black else AboutDark.ButtonInk
    val nameInk = if (c.light) ink else AboutDark.Name
    val maker = if (c.light) androidx.compose.ui.graphics.Color(0xFF393939) else AboutDark.MadeBy
    val shape = SmoothCornerShape(a.ButtonCorner)
    Column {
        Box(Modifier.size(stretched(a.NameWidth, extra), a.NameHeight)) {
            androidx.compose.foundation.text.BasicTextField(
                typedName.value, { typedName.value = it.take(256) }, Modifier.fillMaxWidth().paddingFromBaseline(top = a.NameBaseline),
                textStyle = androidx.compose.ui.text.TextStyle(color = nameInk, fontSize = 20.5.sp, fontWeight = FontWeight.Bold), singleLine = true,
                cursorBrush = androidx.compose.ui.graphics.SolidColor(c.accent),
            )
        }
        Spacer(Modifier.height(a.CardTop - a.NameHeight))
        Box(Modifier.offset(x = a.CardX).size(stretched(a.CardWidth, extra), a.CardHeight).clip(SmoothCornerShape(a.CardCorner)).background(card)) {
            Box(Modifier.align(Alignment.TopCenter).offset(y = a.PictureTop).size(a.Picture).clip(CircleShape).background(if (c.light) androidx.compose.ui.graphics.Color(0xFFC9C9C9) else AboutDark.Picture), contentAlignment = Alignment.Center) {
                if (picture != null) Image(picture, null, Modifier.fillMaxSize(), contentScale = androidx.compose.ui.layout.ContentScale.Crop)
                else Icon(PcIcons.Brush, null, Modifier.size(52.dp), tint = c.glyph)
            }
            Text(
                "Made by ${about.author.takeIf { it.isNotBlank() } ?: "ProCraft"}", Modifier.align(Alignment.TopCenter).paddingFromBaseline(top = a.MadeByBaseline).padding(horizontal = 12.dp),
                color = maker, fontSize = 22.sp, maxLines = 1,
            )
            signature?.let {
                Image(
                    it, null, Modifier.align(Alignment.TopCenter).offset(y = a.SignatureTop).fillMaxWidth().height(a.SignatureHeight).padding(vertical = (a.SignatureHeight - a.SignatureInk) / 2),
                    contentScale = androidx.compose.ui.layout.ContentScale.Fit, colorFilter = ColorFilter.tint(if (c.light) maker else AboutDark.Signature),
                )
            }
        }
        Spacer(Modifier.height(a.CardToButtons))
        Box(
            Modifier.offset(x = a.CardX).size(stretched(a.CardWidth, extra), a.NewPoint).clip(shape).background(button).clickable {
                vm.alert = AlertShown("New reset point?", "Reset brush will bring it back to how it is now. You can't undo this.", "Make", danger = false) { session.studioNewResetPoint(); changed() }
            }.padding(start = a.WordsX),
            contentAlignment = Alignment.CenterStart,
        ) {
            Text("Create new reset point", color = ink, fontSize = 17.sp, maxLines = 1)
        }
        Spacer(Modifier.height(a.ButtonGap))
        val made = about.resetMade
        Column(
            Modifier.offset(x = a.CardX).size(stretched(a.CardWidth, extra), if (made != null) a.ResetTall else a.NewPoint).clip(shape).background(button).clickable {
                vm.alert = AlertShown("Reset this brush?", "It goes back to its last reset point, or to how it came. You can't undo this.", "Reset") { session.studioReset(); changed() }
            }.padding(start = a.WordsX),
            verticalArrangement = Arrangement.Center,
        ) {
            Text("Reset brush", color = ink, fontSize = 17.sp, maxLines = 1)
            if (made != null) {
                Spacer(Modifier.height(5.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.size(17.dp).clip(CircleShape).background(c.accent), contentAlignment = Alignment.Center) {
                        Icon(PcIcons.Tick, null, Modifier.size(11.dp), tint = androidx.compose.ui.graphics.Color.White)
                    }
                    Spacer(Modifier.width(9.dp))
                    Text("Last reset point: ${resetPointText(made)}", color = ink, fontSize = 13.sp, maxLines = 1)
                }
            }
        }
    }
}

/** When a reset point was made (seconds since 1970), as the short date and time with a comma between. */
fun resetPointText(seconds: Long, zone: java.util.TimeZone = java.util.TimeZone.getDefault(), locale: java.util.Locale = java.util.Locale.getDefault()): String {
    val day = java.util.Date(seconds * 1000)
    val date = java.text.DateFormat.getDateInstance(java.text.DateFormat.SHORT, locale).apply { timeZone = zone }.format(day)
    val time = java.text.DateFormat.getTimeInstance(java.text.DateFormat.SHORT, locale).apply { timeZone = zone }.format(day)
    return "$date, $time"
}
