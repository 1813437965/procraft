package io.github.artcraftandroid.procraftpocket

import android.content.Context
import android.os.SystemClock
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.viewModelScope
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.LayerInfo
import io.github.artcraftandroid.procraft.core.LayerType
import io.github.artcraftandroid.procraft.core.ShownRow
import io.github.artcraftandroid.procraft.core.blendModes
import io.github.artcraftandroid.procraft.core.rowHoldSeconds
import io.github.artcraftandroid.procraft.ui.PcIcons
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A layer's options, in the phone's order: what each does, by the core. */
val LAYER_OPTIONS: List<Pair<String, (CanvasSession, LayerInfo) -> Unit>> = listOf(
    "Rename" to { _, _ -> },
    "Select" to { s, l -> s.selectLayerContents(l.id) },
    "Copy" to { s, _ -> s.copyLayer() },
    "Fill Layer" to { s, l -> s.fillLayer(l.id) },
    "Clear" to { s, _ -> s.clearLayer() },
    "Alpha Lock" to { s, l -> s.setLayerAlphaLock(l.id, !l.alphaLock) },
    "Mask" to { s, l -> s.addMask(l.id) },
    "Clipping Mask" to { s, l -> s.setLayerClipped(l.id, !l.clipped) },
    "Invert" to { s, l -> s.invertLayer(l.id) },
    "Reference" to { s, l -> s.setLayerReference(l.id, !l.reference) },
    "Merge Down" to { s, l -> s.mergeDown(l.id) },
    "Combine Down" to { s, l -> s.combineDown(l.id) },
)

/** A text layer's options, in the phone's order (Edit Text and Rasterize are the app's to do). */
val TEXT_LAYER_OPTIONS = listOf("Rename", "Select", "Copy", "Mask", "Clipping Mask", "Edit Text", "Rasterize", "Reference", "Merge Down", "Combine Down")

/** A blend mode's letter on a layer's row (Normal shows N). */
fun blendLetter(name: String): String = name.firstOrNull()?.uppercase() ?: "N"

/** The layer list's sizes, as measured on the phone (from a row's left, x 28 on the screen). */
object LayerListSize {
    /** A row swiped left: its content 246 to the left, Lock, Duplicate and Delete 78 wide, 81 apart, from 99. */
    val SwipeShift = 246.dp
    val SwipeButton = 78.dp
    val SwipePitch = 81.dp
    val SwipeFirstX = 99.dp
    val SwipeCorner = 12.dp

    /** How far a row is dragged across before it opens or closes (not measured). */
    val SwipeOpens = 40.dp

    /** A group's row: 42 tall open (a 4-pt bar 93 wide at 4 in place of the thumbnail), 79 closed (a miniature 93 × 70 at (4, 4)). */
    val GroupRow = 42.dp
    val ClosedGroupRow = 79.dp
    val GroupBarX = 4.dp
    val GroupBarWidth = 93.dp
    val GroupBar = 4.dp
    val MiniX = 4.dp
    val MiniTop = 4.dp
    val MiniWidth = 93.dp
    val MiniHeight = 70.dp
    val MiniRowPitch = 18.dp
    val MiniThumbWidth = 26.dp
    val MiniThumbHeight = 17.dp

    /** A group's layers stand 21 further in. */
    val Depth = 21.dp

    /** The plain menus open at the rows' left. */
    val RowsX = 28.dp
}

/** The swiped row's buttons' left sides, from the row's left: Lock, Duplicate, Delete. */
fun swipeButtonsX(): List<Dp> = List(3) { LayerListSize.SwipeFirstX + LayerListSize.SwipePitch * it }

/** A row's height: a layer's 66, a group's 42 open or 79 closed. */
fun layerRowHeight(group: Boolean, collapsed: Boolean): Dp = when {
    !group -> PocketSize.LayerRowHeight
    collapsed -> LayerListSize.ClosedGroupRow
    else -> LayerListSize.GroupRow
}

/**
 * The rows the list shows of [items] (top first, a group's layers under it), each with its depth:
 * the layers of a closed group (or one inside a closed group) left out.
 */
fun <T> layerLines(items: List<T>, id: (T) -> ULong, parent: (T) -> ULong?, collapsed: (T) -> Boolean): List<Pair<T, Int>> {
    val byId = items.associateBy(id)
    fun depth(t: T): Int {
        var d = 0
        var p = parent(t)
        while (p != null && d < items.size) {
            d++
            p = byId[p]?.let(parent)
        }
        return d
    }
    fun hidden(t: T): Boolean {
        var p = parent(t)
        var n = 0
        while (p != null && n++ < items.size) {
            val g = byId[p] ?: return false
            if (collapsed(g)) return true
            p = parent(g)
        }
        return false
    }
    return items.filterNot(::hidden).map { it to depth(it) }
}

/** Layer Actions (…): one layer chosen, or several (picked through Select All). */
fun layerActionNames(several: Boolean): List<List<String>> =
    if (several) {
        listOf(listOf("Deselect All"), listOf("Group", "Merge"), listOf("Share", "Duplicate"), listOf("Delete"))
    } else {
        listOf(listOf("Select All"), listOf("Share", "Duplicate"), listOf("Delete"))
    }

/** A selected group's menu. */
val GROUP_OPTIONS = listOf("Rename", "Ungroup", "Flatten")

/** The swiped row's buttons' colours: light as measured (grey, red); dark from the panel's own. */
private data class SwipeColors(val grey: Color, val label: Color, val red: Color, val picked: Color, val bar: Color)

@Composable
private fun swipeColors(): SwipeColors {
    val c = LocalPocketColors.current
    return if (c.light) {
        SwipeColors(Color(0xFFE4E4E4), Color(0xFF565756), Color(0xFFFE473D), Color(0xFF7ABEF8), Color(0xFFD2D4D5))
    } else {
        SwipeColors(c.layerRow, c.rowText, Color(0xFFFE473D), c.accent.copy(alpha = 0.55f), c.thumb.copy(alpha = 0.4f))
    }
}

/**
 * The layers sheet: its title with Layer Actions (…, blue while several are picked) and Add (+),
 * the layers top first (the current one blue, those picked light blue; a group's layers in under
 * it), the background colour last. A tap on the current layer opens its options, on a group its
 * own; on the blend letter, the opacity and blend modes in the list's place. A row swiped left
 * shows Lock, Duplicate and Delete; held, it is dragged to another place.
 */
@Composable
fun LayersSheet(vm: PocketViewModel, session: CanvasSession) {
    val c = LocalPocketColors.current
    var detent by remember { mutableStateOf(Detent.Half) }
    var blend by remember { mutableStateOf<ULong?>(null) }
    // Layer opacity's QuickMenu button: the layer's opacity over its blend modes at once
    LaunchedEffect(vm.opacityAsked) {
        val asked = vm.opacityAsked ?: return@LaunchedEffect
        vm.opacityAsked = null
        blend = asked
    }
    var renaming by remember { mutableStateOf<ULong?>(null) }
    var swiped by remember { mutableStateOf<ULong?>(null) }
    var dragging by remember { mutableStateOf<ULong?>(null) }
    var dragged by remember { mutableFloatStateOf(0f) }
    // Back: the blend modes give the list back, a swiped row closes, then the sheet goes
    InnerBack(blend != null || swiped != null, vm) { if (blend != null) blend = null else swiped = null }
    val rev = vm.revision
    val layers = remember(rev) { session.layers() }
    val lines = remember(layers) { layerLines(layers, { it.id }, { it.parent }, { it.collapsed }) }
    val modes = remember { blendModes() }
    val several = layers.count { it.current || it.picked } > 1
    val density = LocalDensity.current
    val context = LocalContext.current
    val screenHeight = LocalConfiguration.current.screenHeightDp.dp
    val safeTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val actionsAt = remember { AnchorBox() }
    // where each row lies on the screen, for a drag to land by and a menu to open from
    val rowsAt = remember { mutableMapOf<ULong, AnchorBox>() }
    val hover = remember { Hover() }
    fun changed() = vm.changed()
    PocketSheet(detent, { detent = it }, { vm.open(null) }, fill = c.layersSheet) {
        SheetHeader("Layers", onTitle = { blend = null }, titleX = PocketSize.SheetTitleInset) {
            Box(Modifier.anchored(actionsAt, density)) {
                RoundButton(PcIcons.More, "Layer Actions", fill = if (several) c.accent else null, tint = if (several) c.onAccent else null) {
                    val at = actionsAt.at ?: return@RoundButton
                    vm.menu = glassMenu(layerActions(vm, session, several, context), at, screenHeight)
                }
            }
            RoundButton(PcIcons.Add, "Add a Layer") { session.addLayer(); changed() }
        }
        val b = blend?.let { id -> layers.firstOrNull { it.id == id } }
        Column(Modifier.verticalScroll(rememberScrollState(), enabled = dragging == null).padding(start = PocketSize.LayerRowsX - PocketSize.SheetInset, end = 20.dp)) {
            if (b != null) {
                BlendList(session, b, modes) { changed() }
            } else {
                for ((l, depth) in lines) {
                    val box = rowsAt.getOrPut(l.id) { AnchorBox() }
                    val group = l.kind == LayerType.GROUP
                    LayerLine(
                        session, l, depth, rev, modes.firstOrNull { it.id == l.blend }?.name ?: "Normal",
                        open = swiped == l.id, renaming = renaming == l.id,
                        lift = if (dragging == l.id) dragged else null,
                        children = if (group && l.collapsed) layers.filter { it.parent == l.id } else emptyList(),
                        modifier = Modifier.anchored(box, density).pointerInput(l.id, lines) {
                            detectDragGesturesAfterLongPress(
                                onDragStart = {
                                    swiped = null
                                    dragging = l.id
                                    dragged = 0f
                                    hover.reset()
                                },
                                onDrag = { ch, d ->
                                    ch.consume()
                                    dragged += d.y
                                    val mid = (box.at?.centreY ?: 0.dp) + with(density) { dragged.toDp() }
                                    hover.over(lines.firstOrNull { (r, _) -> r.id != l.id && rowsAt[r.id]?.at?.let { mid in it.top..it.bottom } == true }?.first?.id)
                                },
                                onDragEnd = {
                                    val mid = (box.at?.centreY ?: 0.dp) + with(density) { dragged.toDp() }
                                    val shown = lines.mapNotNull { (r, _) -> rowsAt[r.id]?.at?.let { a -> ShownRow(r.id, a.top.value, a.bottom.value) } }
                                    val place = session.rowDrop(l.id, shown, mid.value, hover.held())
                                    session.dropRow(l.id, place)
                                    dragging = null
                                    dragged = 0f
                                    changed()
                                },
                                onDragCancel = {
                                    dragging = null
                                    dragged = 0f
                                },
                            )
                        }.pointerInput(l.id) {
                            var dx = 0f
                            detectHorizontalDragGestures(
                                onDragStart = { dx = 0f },
                                onDragEnd = {
                                    val opens = LayerListSize.SwipeOpens.toPx()
                                    if (dx < -opens) swiped = l.id else if (dx > opens && swiped == l.id) swiped = null
                                },
                            ) { _, d -> dx += d }
                        },
                        onTap = {
                            when {
                                swiped != null -> swiped = null
                                l.current && !several -> {
                                    val a = box.at ?: return@LayerLine
                                    val names = if (group) GROUP_OPTIONS else if (l.text) TEXT_LAYER_OPTIONS else LAYER_OPTIONS.map { it.first }
                                    val (x, y) = plainMenuOrigin(LayerListSize.RowsX, a.centreY, names.size, screenHeight, safeTop)
                                    val items = if (group) {
                                        listOf(
                                            MenuItem("Rename") { renaming = l.id },
                                            MenuItem("Ungroup") { session.ungroup(l.id); changed() },
                                            MenuItem("Flatten") { session.flattenGroup(l.id); changed() },
                                        )
                                    } else if (l.text) {
                                        val acts = LAYER_OPTIONS.toMap()
                                        TEXT_LAYER_OPTIONS.map { name ->
                                            MenuItem(name) {
                                                when (name) {
                                                    "Rename" -> renaming = l.id
                                                    "Edit Text" -> vm.editText(l)
                                                    "Rasterize" -> {
                                                        session.rasterizeLayer(l.id)
                                                        changed()
                                                    }
                                                    else -> {
                                                        acts[name]?.invoke(session, l)
                                                        changed()
                                                    }
                                                }
                                            }
                                        }
                                    } else {
                                        LAYER_OPTIONS.map { (name, act) ->
                                            MenuItem(name) { if (name == "Rename") renaming = l.id else { act(session, l); changed() } }
                                        }
                                    }
                                    vm.menu = MenuShown(listOf(items), x, y, plain = true)
                                }
                                else -> { session.selectLayer(l.id); changed() }
                            }
                        },
                        onBlend = { blend = l.id },
                        onVisible = { session.setLayerVisible(l.id, !l.visible); changed() },
                        onChevron = { session.setGroupCollapsed(l.id, !l.collapsed); changed() },
                        onSwipe = { i ->
                            swiped = null
                            when (i) {
                                0 -> session.setLayerLocked(l.id, !l.locked)
                                1 -> session.duplicateLayer(l.id)
                                else -> session.deleteLayer(l.id)
                            }
                            changed()
                        },
                        onRename = { name ->
                            renaming = null
                            if (name != null && name.isNotBlank() && name != l.name) {
                                session.renameLayer(l.id, name.trim())
                                changed()
                            }
                        },
                    )
                }
                BackgroundRow(session, rev) { changed() }
            }
        }
    }
}

/** Which row a dragged one is over, and since when: held there a moment, it goes into it. */
private class Hover {
    private var id: ULong? = null
    private var since = 0L

    fun reset() {
        id = null
        since = 0L
    }

    fun over(row: ULong?) {
        if (row != id) {
            id = row
            since = SystemClock.uptimeMillis()
        }
    }

    fun held(): ULong? = id?.takeIf { SystemClock.uptimeMillis() - since >= (rowHoldSeconds() * 1000f).toLong() }
}

/** Layer Actions' rows: what each does to the chosen layers. */
private fun layerActions(vm: PocketViewModel, session: CanvasSession, several: Boolean, context: Context): List<List<MenuItem>> {
    val current = session.layers().firstOrNull { it.current }
    fun done() = vm.changed()
    val acts = mapOf(
        "Select All" to MenuItem("Select All", PcIcons.MenuSelectAll) { session.pickAllLayers(); done() },
        "Deselect All" to MenuItem("Deselect All", PcIcons.MenuSelectAll) { current?.let { session.selectLayer(it.id) }; done() },
        "Group" to MenuItem("Group", PcIcons.MenuGroup) { session.groupPicked(); done() },
        "Merge" to MenuItem("Merge", PcIcons.MenuMerge) { session.mergePicked(); done() },
        "Share" to MenuItem("Share", PcIcons.MenuShare) { shareLayers(vm, session, context) },
        "Duplicate" to MenuItem("Duplicate", PcIcons.MenuDuplicate) {
            if (several) session.duplicatePicked() else current?.let { session.duplicateLayer(it.id) }
            done()
        },
        "Delete" to MenuItem("Delete", PcIcons.MenuTrash, danger = true) {
            if (several) session.deletePicked() else current?.let { session.deleteLayer(it.id) }
            done()
        },
    )
    return layerActionNames(several).map { section -> section.map { acts.getValue(it) } }
}

/** The chosen layers as PNG files, handed to the app the user picks. */
private fun shareLayers(vm: PocketViewModel, session: CanvasSession, context: Context) {
    vm.viewModelScope.launch {
        val files = withContext(Dispatchers.IO) {
            runCatching { session.exportChosenPngs(freshShareFolder(context, "layers").path).map(::File) }.getOrNull()
        }
        if (files.isNullOrEmpty()) vm.say("Share", "the layers couldn't be written") else shareFiles(context, files)
    }
}

/** Opacity over the blend modes, the layer's own blue. */
@Composable
private fun BlendList(session: CanvasSession, l: LayerInfo, modes: List<io.github.artcraftandroid.procraft.core.BlendModeInfo>, changed: () -> Unit) {
    val c = LocalPocketColors.current
    SliderRow("Opacity", l.opacity, percentText(l.opacity), Dp.Unspecified) { session.setLayerOpacity(l.id, it, true); changed() }
    for (m in modes) {
        val on = m.id == l.blend
        Row(
            Modifier.fillMaxWidth().height(37.5.dp).clip(SmoothCornerShape(10.dp)).background(if (on) c.accent else Color.Transparent)
                .clickable { session.setLayerBlend(l.id, m.id); changed() }.padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) { Text(m.name, color = if (on) c.onAccent else c.rowText, fontSize = 17.sp) }
    }
}

/**
 * A row of the list at [depth]: a layer (thumbnail, name, blend letter, visibility) or a group
 * (a bar or, closed, a miniature of its layers; its chevron). Swiped [open], its content slides
 * left over Lock, Duplicate and Delete; [lift] is how far it is being dragged.
 */
@Composable
private fun LayerLine(
    session: CanvasSession,
    l: LayerInfo,
    depth: Int,
    rev: Int,
    blend: String,
    open: Boolean,
    renaming: Boolean,
    lift: Float?,
    children: List<LayerInfo>,
    modifier: Modifier,
    onTap: () -> Unit,
    onBlend: () -> Unit,
    onVisible: () -> Unit,
    onChevron: () -> Unit,
    onSwipe: (Int) -> Unit,
    onRename: (String?) -> Unit,
) {
    val c = LocalPocketColors.current
    val k = swipeColors()
    val s = LayerListSize
    val group = l.kind == LayerType.GROUP
    val tall = layerRowHeight(group, l.collapsed)
    val shift by animateDpAsState(if (open) -s.SwipeShift else 0.dp, label = "swipe")
    val ink = if (l.current || l.picked) c.onAccent else c.rowText
    val fill = when {
        l.current -> c.accent
        l.picked -> k.picked
        else -> c.layerRow
    }
    Box(
        modifier.padding(start = s.Depth * depth, bottom = PocketSize.LayerPitch - PocketSize.LayerRowHeight).fillMaxWidth().height(tall)
            .graphicsLayer { if (lift != null) { translationY = lift; shadowElevation = 12f } },
    ) {
        if (open || shift != 0.dp) {
            for ((i, x) in swipeButtonsX().withIndex()) {
                val label = listOf(if (l.locked) "Unlock" else "Lock", "Duplicate", "Delete")[i]
                Box(
                    Modifier.offset(x = x).size(s.SwipeButton, tall).clip(SmoothCornerShape(s.SwipeCorner)).background(if (i == 2) k.red else k.grey)
                        .clickable { onSwipe(i) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(label, color = if (i == 2) Color.White else k.label, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                }
            }
        }
        Row(
            Modifier.offset(x = shift).fillMaxWidth().fillMaxHeight().clip(SmoothCornerShape(12.dp)).background(fill).clickable(onClick = onTap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (group) {
                if (l.collapsed) Miniature(children, Modifier.padding(start = s.MiniX)) else {
                    Box(Modifier.padding(start = s.GroupBarX).size(s.GroupBarWidth, s.GroupBar).clip(SmoothCornerShape(2.dp)).background(k.bar))
                }
                Spacer(Modifier.width(PocketSize.LayerNameX - PocketSize.LayerRowsX - s.GroupBarX - s.GroupBarWidth))
            } else {
                LayerThumb(session, l, rev)
                Spacer(Modifier.width(PocketSize.LayerNameX - PocketSize.LayerRowsX - PocketSize.LayerThumbWidth - 3.7.dp))
            }
            Box(Modifier.weight(1f)) {
                if (renaming) NameField(l.name, ink, onRename) else Text(l.name, color = ink, fontSize = 17.sp, maxLines = 1)
            }
            Box(
                Modifier.size(PocketSize.LayerTouchWidth, PocketSize.LayerTouchHeight).clickable(onClick = if (group) onChevron else onBlend),
                contentAlignment = Alignment.Center,
            ) {
                if (group) {
                    Icon(if (l.collapsed) PcIcons.ChevronRight else PcIcons.ChevronDown, if (l.collapsed) "Open group" else "Close group", Modifier.size(20.dp), tint = ink)
                } else {
                    Text(blendLetter(blend), color = ink, fontSize = 15.sp, fontWeight = FontWeight.Bold)
                }
            }
            CheckBox(l.visible, ink, onVisible)
        }
    }
}

/** A layer's thumbnail, read off the main thread. */
@Composable
private fun LayerThumb(session: CanvasSession, l: LayerInfo, rev: Int) {
    val c = LocalPocketColors.current
    val thumb by produceState<ImageBitmap?>(null, l.id, rev) {
        value = withContext(Dispatchers.IO) { session.layerThumbnail(l.id, 174u)?.toImageBitmap() }
    }
    Box(Modifier.padding(start = 3.7.dp).size(PocketSize.LayerThumbWidth, PocketSize.LayerThumbHeight).clip(SmoothCornerShape(8.dp)).background(c.thumb)) {
        thumb?.let { Image(it, l.name, Modifier.size(PocketSize.LayerThumbWidth, PocketSize.LayerThumbHeight), contentScale = ContentScale.Fit) }
    }
}

/** A closed group's picture: its layers' rows drawn small, 18 apart. */
@Composable
private fun Miniature(children: List<LayerInfo>, modifier: Modifier) {
    val c = LocalPocketColors.current
    val s = LayerListSize
    Column(modifier.size(s.MiniWidth, s.MiniHeight).clip(SmoothCornerShape(6.dp)).padding(top = 1.dp)) {
        for (child in children.take((s.MiniHeight / s.MiniRowPitch).toInt())) {
            Row(Modifier.height(s.MiniRowPitch), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(s.MiniThumbWidth, s.MiniThumbHeight).clip(SmoothCornerShape(2.dp)).background(c.thumb))
                Spacer(Modifier.width(6.dp))
                Text(child.name, Modifier.width(32.dp), color = c.rowText, fontSize = 6.sp, maxLines = 1)
                Text("N", color = c.rowText, fontSize = 5.sp, fontWeight = FontWeight.Bold)
                Spacer(Modifier.width(4.dp))
                Box(Modifier.size(6.dp).clip(SmoothCornerShape(1.5.dp)).background(if (child.visible) c.rowText else Color.Transparent).border(0.5.dp, c.rowText, SmoothCornerShape(1.5.dp)))
            }
        }
    }
}

/** The name being typed in place of the row's, kept at Done (or dropped when left empty). */
@Composable
private fun NameField(name: String, ink: Color, onDone: (String?) -> Unit) {
    var text by remember(name) { mutableStateOf(name) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    BasicTextField(
        text, { text = it }, Modifier.fillMaxWidth().focusRequester(focus),
        textStyle = TextStyle(color = ink, fontSize = 17.sp), singleLine = true, cursorBrush = SolidColor(ink),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { onDone(text) }),
    )
}

@Composable
private fun CheckBox(on: Boolean, ink: Color, onTap: () -> Unit) {
    Box(Modifier.size(PocketSize.LayerTouchWidth, PocketSize.LayerTouchHeight).clickable(onClick = onTap), contentAlignment = Alignment.Center) {
        Box(Modifier.size(22.dp).clip(SmoothCornerShape(6.dp)).background(if (on) ink else Color.Transparent).border(1.5.dp, ink, SmoothCornerShape(6.dp)), contentAlignment = Alignment.Center) {
            if (on) Icon(PcIcons.Tick, null, Modifier.size(18.dp), tint = if (ink == Color.White) Color(0xFF0A8BFD) else Color.White)
        }
    }
}

@Composable
private fun BackgroundRow(session: CanvasSession, rev: Int, changed: () -> Unit) {
    val c = LocalPocketColors.current
    val bg = remember(rev) { session.background() }
    Row(
        Modifier.fillMaxWidth().height(PocketSize.BackgroundRowHeight).clip(SmoothCornerShape(12.dp)).background(c.layerRow),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.padding(start = 8.dp).size(PocketSize.LayerThumbWidth - 8.dp, 34.dp).clip(SmoothCornerShape(8.dp)).background(Color(bg.r, bg.g, bg.b)))
        Spacer(Modifier.width(12.dp))
        Text("Background color", Modifier.weight(1f), color = c.rowText, fontSize = 17.sp)
        CheckBox(bg.visible, c.rowText) { session.setBackgroundVisible(!bg.visible); changed() }
    }
}
