package io.github.artcraftandroid.procraftpocket

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.Adjustment
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.SelectKind
import io.github.artcraftandroid.procraft.core.SelectTouch
import io.github.artcraftandroid.procraft.core.SelectionDisplay
import io.github.artcraftandroid.procraft.core.SelectionJoin
import io.github.artcraftandroid.procraft.core.TextAlignment
import io.github.artcraftandroid.procraft.core.TextInfo
import io.github.artcraftandroid.procraft.core.TransformAction
import io.github.artcraftandroid.procraft.core.TransformKind
import io.github.artcraftandroid.procraft.core.TransformTouch
import io.github.artcraftandroid.procraft.ui.PcIcons

/** The adjustments in the phone's four groups, each with its name. */
val ADJUSTMENT_GROUPS: List<List<Pair<Adjustment, String>>> = listOf(
    listOf(Adjustment.HSB to "Hue, Saturation, Brightness", Adjustment.COLOR_BALANCE to "Color Balance", Adjustment.CURVES to "Curves", Adjustment.GRADIENT_MAP to "Gradient Map"),
    listOf(Adjustment.GAUSSIAN_BLUR to "Gaussian Blur", Adjustment.MOTION_BLUR to "Motion Blur", Adjustment.PERSPECTIVE_BLUR to "Perspective Blur"),
    listOf(
        Adjustment.NOISE to "Noise", Adjustment.SHARPEN to "Sharpen", Adjustment.BLOOM to "Bloom", Adjustment.GLITCH to "Glitch",
        Adjustment.HALFTONE to "Halftone", Adjustment.CHROMATIC_ABERRATION to "Chromatic Aberration",
    ),
    listOf(Adjustment.LIQUIFY to "Liquify", Adjustment.CLONE to "Clone"),
)

/**
 * A tap on an adjustment: it begins at once; on a text layer ([onTextLayer]) the layer is first
 * made a picture without asking ([rasterize]: its name kept, its words no longer edited), as
 * measured. (Painting on a text layer still asks.)
 */
fun adjustmentTap(onTextLayer: Boolean, rasterize: () -> Unit, begin: () -> Unit) {
    if (onTextLayer) rasterize()
    begin()
}

/**
 * Adjustments: the list in its grouped cards; a tap starts that adjustment on the current layer
 * (nothing, on an empty one; on a text layer, once it is rasterized: [adjustmentTap]) and shows its
 * bar or card at the bottom ([AdjustmentPanel]).
 */
@Composable
fun AdjustmentsSheet(vm: PocketViewModel, session: CanvasSession) {
    var detent by remember { mutableStateOf(Detent.Half) }
    var open by remember { mutableStateOf<Pair<Adjustment, String>?>(null) }
    var ended by remember { mutableStateOf(false) }
    DisposableEffect(open) {
        val was = open
        // Clone open: the cluster's Paint button shows Clone's glyph
        vm.cloning = was?.first == Adjustment.CLONE
        onDispose {
            vm.cloning = false
            // leaving with an adjustment open keeps it, as Done does
            if (was != null && !ended) session.adjustmentEnd(true)
        }
    }
    // an adjustment a QuickMenu button asked for opens at once, as its row's tap opens it
    LaunchedEffect(vm.adjustAsked) {
        val asked = vm.adjustAsked ?: return@LaunchedEffect
        vm.adjustAsked = null
        val a = ADJUSTMENT_GROUPS.flatten().firstOrNull { it.first == asked } ?: return@LaunchedEffect
        if (open == null) {
            adjustmentTap(vm.textLayerInUse(), { vm.rasterizeInUse() }) {
                if (session.adjustmentStart(a.first)) {
                    ended = false
                    open = a
                }
            }
        }
    }
    val adjusting = open
    if (adjusting == null) {
        PocketSheet(detent, { detent = it }, { vm.open(null) }) {
            SheetHeader("Adjustments", titleX = PocketSize.AdjustmentsTitleX)
            Column(Modifier.verticalScroll(rememberScrollState())) {
                for (group in ADJUSTMENT_GROUPS) {
                    RowGroup {
                        for (a in group) {
                            GroupRow(a.second, onClick = {
                                adjustmentTap(vm.textLayerInUse(), { vm.rasterizeInUse() }) {
                                    if (session.adjustmentStart(a.first)) {
                                        ended = false
                                        open = a
                                    }
                                }
                            })
                        }
                    }
                }
            }
        }
    } else {
        AdjustmentPanel(vm, session, adjusting.first, adjusting.second) {
            ended = true
            session.adjustmentEnd(true)
            open = null
            vm.open(null)
            vm.changed()
        }
    }
}

/** The selection kinds, in order (Freehand first chosen). */
val SELECT_KINDS = listOf(SelectKind.AUTOMATIC to "Automatic", SelectKind.FREEHAND to "Freehand", SelectKind.RECTANGLE to "Rectangle", SelectKind.ELLIPSE to "Ellipse")

/**
 * Selection: a small sheet of the four kinds; pulled up, the six buttons and Feather and Save &
 * Load under them. While open, touches on the canvas select as the core does.
 */
@Composable
fun SelectionSheet(vm: PocketViewModel, session: CanvasSession) {
    var tall by remember { mutableStateOf(false) }
    var kind by remember { mutableIntStateOf(1) }
    var removing by remember { mutableStateOf(false) }
    val rev = vm.revision
    val selected = remember(rev) { session.hasSelection() }
    val join = if (removing && selected) SelectionJoin.REMOVE else SelectionJoin.ADD
    DisposableEffect(kind, join) {
        session.setTouchSelecting(SelectTouch(SELECT_KINDS[kind].first, join, 0.5f))
        onDispose { session.setTouchSelecting(null) }
    }
    DisposableEffect(Unit) { onDispose { session.closeSelectionTool(false) } }
    var page by remember { mutableStateOf(SelectionPage.Tools) }
    // Back on Feather or Save & Load gives the tools back, as the page's own back does
    InnerBack(page != SelectionPage.Tools, vm) { page = SelectionPage.Tools }
    if (page != SelectionPage.Tools) {
        val feather = page == SelectionPage.Feather
        // leaving Feather (Back, the sheet pulled down or closed) makes its feathering one step
        DisposableEffect(page) { onDispose { if (feather) vm.featherDone() } }
        ToolSheet(vm, true, { if (!it) page = SelectionPage.Tools }, SelectionPageSize.Tall) {
            if (feather) {
                FeatherPage(vm.featherAmount, { vm.featherTo(it) }) { page = SelectionPage.Tools }
            } else {
                SavedSelectionsPage(vm.savedSelections, selected, { vm.saveSelection() }, { vm.loadSelection(it) }) { page = SelectionPage.Tools }
            }
        }
        return
    }
    ToolSheet(vm, tall, { tall = it }) {
        Segmented(SELECT_KINDS.map { it.second }, kind, stretched(if (tall) PocketSize.SegmentedTallWidth else PocketSize.SegmentedSmallWidth, LocalWidthExtra.current), if (tall) PocketSize.SegmentedTallHeight else PocketSize.SegmentedSmallHeight) { kind = it }
        if (tall) {
            ToolIcons(listOf(
                tool(PcIcons.SelectAdd, true) { removing = false },
                tool(PcIcons.SelectRemove, true) { removing = true },
                tool(PcIcons.Invert, selected) { session.selectInvert(); vm.changed() },
                tool(PcIcons.SelectCopyPaste, selected) { session.copySelectionToLayer(); vm.changed() },
                tool(PcIcons.ColorFill, true) { session.setSelectionDisplay(SelectionDisplay.COLOUR_FILL) },
                tool(PcIcons.ClearSelection, selected) { session.selectNone(); vm.changed() },
            ), lit = if (removing) 1 else 0)
            RowGroup {
                GroupRow("Feather", enabled = selected, onClick = { vm.featherBegin(); page = SelectionPage.Feather }) { Chevron() }
            }
            RowGroup {
                GroupRow("Save & Load", enabled = selected, onClick = { vm.refreshSavedSelections(); page = SelectionPage.Saved }) { Chevron() }
            }
        }
    }
}

/** The transform kinds, in order (Freeform first chosen). */
val TRANSFORM_KINDS = listOf(TransformKind.FREEFORM to "Freeform", TransformKind.UNIFORM to "Uniform", TransformKind.DISTORT to "Distort", TransformKind.WARP to "Warp")

/**
 * Transform: a small sheet of the four kinds; pulled up, Snapping, the flips, Rotate 45°, Fit and
 * Reset, then Interpolation. Snapping and Interpolation open their pages in the sheet, Back
 * returning; both kept between runs.
 */
@Composable
fun TransformSheet(vm: PocketViewModel, session: CanvasSession) {
    var tall by remember { mutableStateOf(false) }
    var kind by remember { mutableIntStateOf(0) }
    var page by remember { mutableStateOf(TransformPage.Tools) }
    // Back on Snapping or Interpolation gives the tools back, as the page's own back does
    InnerBack(page != TransformPage.Tools, vm) { page = TransformPage.Tools }
    DisposableEffect(Unit) {
        // the box drawn over the canvas; a warp lays its mesh over what began
        val first = TRANSFORM_KINDS[kind].first
        session.transformSetInterpolation(vm.transformInterpolation)
        session.transformSetGuides(vm.transformGuides)
        vm.showTransform(session.transformBegin()?.let { session.transformSetKind(first) ?: it }, first)
        session.setTouchTransforming(TransformTouch(vm.advancedMesh))
        onDispose {
            session.setTouchTransforming(null)
            session.transformEnd(true)
            vm.clearTransform()
            vm.changed()
        }
    }
    // a warp's touches take all 16 of its points with the Advanced Mesh, only its corners without
    LaunchedEffect(vm.advancedMesh) { session.setTouchTransforming(TransformTouch(vm.advancedMesh)) }
    fun act(a: TransformAction) {
        vm.showTransform(session.transformApply(a))
        vm.changed()
    }
    if (page != TransformPage.Tools) {
        val snapping = page == TransformPage.Snapping
        ToolSheet(vm, true, { if (!it) page = TransformPage.Tools }, if (snapping) TransformPageSize.SnappingTall else TransformPageSize.InterpolationTall) {
            if (snapping) {
                SnappingPage(vm.transformGuides, { vm.changeTransformGuides(it) }) { page = TransformPage.Tools }
            } else {
                InterpolationPage(vm.transformInterpolation, { vm.chooseInterpolation(it) }) { page = TransformPage.Tools }
            }
        }
        return
    }
    ToolSheet(vm, tall, { tall = it }) {
        Segmented(TRANSFORM_KINDS.map { it.second }, kind, stretched(if (tall) PocketSize.SegmentedTallWidth else PocketSize.SegmentedSmallWidth, LocalWidthExtra.current), if (tall) PocketSize.SegmentedTallHeight else PocketSize.SegmentedSmallHeight) {
            kind = it
            vm.showTransform(session.transformSetKind(TRANSFORM_KINDS[it].first), TRANSFORM_KINDS[it].first)
        }
        if (tall) {
            // a warp has the Advanced Mesh in Snapping's place, blue while on
            val warp = TRANSFORM_KINDS[kind].first == TransformKind.WARP
            val names = transformToolNames(warp)
            ToolIcons(listOf(
                if (warp) tool(PcIcons.AdvancedMesh, true, names[0]) { vm.toggleAdvancedMesh() } else tool(PcIcons.Snapping, true, names[0]) { page = TransformPage.Snapping },
                tool(PcIcons.FlipHorizontal, true, names[1]) { act(TransformAction.FLIP_HORIZONTAL) },
                tool(PcIcons.FlipVertical, true, names[2]) { act(TransformAction.FLIP_VERTICAL) },
                tool(PcIcons.Rotate45, true, names[3]) { act(TransformAction.ROTATE45) },
                tool(PcIcons.FitToCanvas, true, names[4]) { act(TransformAction.FIT_TO_CANVAS) },
                tool(PcIcons.TransformReset, true, names[5]) { act(TransformAction.RESET) },
            ), lit = if (warp && vm.advancedMesh) 0 else -1)
            RowGroup {
                GroupRow(interpolationRowText(vm.transformInterpolation), onClick = { page = TransformPage.Interpolation }) { Chevron() }
            }
        }
    }
}

/** Selection's sheet shows its tools, or the Feather or Save & Load page. */
enum class SelectionPage { Tools, Feather, Saved }

/** Transform's sheet shows its tools, or the Snapping or Interpolation page. */
enum class TransformPage { Tools, Snapping, Interpolation }

/** A tool's sheet: small (only its kinds) or, pulled up, tall ([pageTall] for a page of it). */
@Composable
private fun ToolSheet(vm: PocketViewModel, tall: Boolean, onTall: (Boolean) -> Unit, pageTall: Dp? = null, content: @Composable () -> Unit) {
    val high = pageTall ?: 259.dp
    PocketSheet(
        if (tall) Detent.Half else Detent.Small, { onTall(it == Detent.Half) }, { vm.open(null) },
        detents = listOf(Detent.Small, Detent.Half), height = if (tall) high else 93.dp, cardHeight = if (tall) high else 93.dp,
    ) {
        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) { content() }
    }
}

/** A button of a tool sheet's row: its glyph, whether it can be used, its name (said aloud) and what it does. */
private class Tool(val icon: ImageVector, val enabled: Boolean, val name: String?, val act: () -> Unit)

private fun tool(icon: ImageVector, enabled: Boolean, name: String? = null, act: () -> Unit) = Tool(icon, enabled, name, act)

/** Transform's row of buttons, pulled up: a warp has the Advanced Mesh where the others have Snapping. */
fun transformToolNames(warp: Boolean): List<String> =
    listOf(if (warp) "Advanced Mesh" else "Snapping", "Flip Horizontal", "Flip Vertical", "Rotate 45°", "Fit to Canvas", "Reset")

@Composable
private fun ToolIcons(icons: List<Tool>, lit: Int) {
    val c = LocalPocketColors.current
    val pitch = spread(PocketSize.ToolIconPitch, icons.size, LocalWidthExtra.current)
    Row(Modifier.padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(pitch - PocketSize.ToolIconWidth)) {
        icons.forEachIndexed { i, t ->
            val enabled = t.enabled
            Box(Modifier.size(PocketSize.ToolIconWidth, PocketSize.ToolIconHeight).clickable(enabled = enabled, onClick = t.act), contentAlignment = Alignment.Center) {
                Icon(t.icon, t.name, Modifier.size(36.dp), tint = when {
                    !enabled -> c.glyph.copy(alpha = 0.3f)
                    i == lit -> c.accent
                    else -> c.glyph
                })
            }
        }
    }
}

@Composable
private fun Chevron() {
    Icon(PcIcons.ChevronRight, null, Modifier.size(20.dp), tint = LocalPocketColors.current.secondaryText)
}

/**
 * One row of Actions: a plain one (a tap does it), one with a switch, or one with a value at the
 * right; first in its card, a section's header standing over the card.
 */
sealed class ActionRow(val name: String) {
    class Header(name: String) : ActionRow(name)
    class Plain(name: String, val enabled: Boolean = true, val act: () -> Unit = {}) : ActionRow(name)
    class Switch(name: String, val on: Boolean, val change: (Boolean) -> Unit) : ActionRow(name)
    class Value(name: String, val value: String, val act: () -> Unit = {}) : ActionRow(name)
    class Slider(name: String, val value: Float, val change: (Float) -> Unit) : ActionRow(name)

    /** A value at the right picked from a menu of [choices] that opens at the row, [chosen] checked. */
    class Choice(name: String, val choices: List<String>, val chosen: Int, val pick: (Int) -> Unit) : ActionRow(name)
}

/** Export time-lapse video: all of it, or cut to 30 seconds (a tap beside the alert: neither). */
private fun askTimeLapseLength(vm: PocketViewModel, session: CanvasSession?) {
    val s = session ?: return
    vm.alert = AlertShown(
        "Video length", "Export the whole time-lapse, or a 30-second cut of it.", "30 Seconds", danger = false,
        other = "Full length", onOther = { vm.exports.shareTimeLapse(s, vm.timeLapse, null) }, icon = PcIcons.Clock,
    ) { vm.exports.shareTimeLapse(s, vm.timeLapse, TIME_LAPSE_CUT_SECONDS) }
}

/** A cut time-lapse's length, seconds. */
const val TIME_LAPSE_CUT_SECONDS = 30

/** Actions' tabs, in order. */
enum class ActionsTab(val label: String) { Add("Add"), Canvas("Canvas"), Share("Share"), Video("Video"), Prefs("Prefs"), Help("Help") }

/** What a row of Actions › Add's first card asks the phone for. */
enum class AddAsk {
    /** The system's document picker, for the kinds of file in [ADD_FILE_TYPES]. */
    Document,

    /** The system's photo picker, pictures only. */
    Photos,

    /** The camera app, writing its picture to [cameraFile]. */
    Camera,

    /** Nothing: new text is made here. */
    Text,
}

/** Actions › Add's first card, in order: each row's name and what it asks for. */
val ADD_ROWS = listOf("Insert a file" to AddAsk.Document, "Insert a photo" to AddAsk.Photos, "Take a photo" to AddAsk.Camera, "Add text" to AddAsk.Text)

/** What the row (or round button) called [name] asks for, if it is one of Add's. */
fun addAsk(name: String): AddAsk? = ADD_ROWS.firstOrNull { it.first == name }?.second

/** The kinds of file Insert a file offers: pictures and videos (a video's or a moving GIF's frames come in as frames). */
val ADD_FILE_TYPES = listOf("image/*", "video/*")

/**
 * New text on the phone is the tablet's on screen made smaller by this: letters 40.6 points tall
 * and a box 310 points wide (shot 63) where the tablet's are 64 and 488.4, whatever the zoom.
 */
const val NEW_TEXT_SCALE = 0.6345f

/** Of the text styles [faces] (name, weight, slanted), the upright one nearest medium (500): new text's. */
fun mediumStyle(faces: List<Triple<String, Int, Boolean>>): String =
    (faces.filter { !it.third }.ifEmpty { faces }).minByOrNull { kotlin.math.abs(it.second - 500) }?.first ?: "Medium"

/**
 * New text as Add text makes it, before the core sizes and places it: "Text" in a medium sans
 * ([style]), centred, in the colour in use ([rgb], 0..1 each).
 */
fun newTextInfo(rgb: List<Float>, style: String): TextInfo = TextInfo(
    text = "Text", font = "sans-serif", style = style, size = 0f,
    kerning = 0f, tracking = 0f, leading = 0f, baseline = 0f, opacity = 1f,
    align = TextAlignment.CENTER, underline = false, outline = false, vertical = false, allCaps = false,
    r = rgb.getOrElse(0) { 0f }, g = rgb.getOrElse(1) { 0f }, b = rgb.getOrElse(2) { 0f },
    x = 0f, y = 0f, width = 0f, runs = emptyList(),
)

/** Actions' rows for [tab], in their grouped cards; Add's first card asks for what [add] is given. */
fun actionGroups(
    tab: ActionsTab,
    vm: PocketViewModel,
    session: CanvasSession?,
    switchInterface: ((String?) -> Unit)? = null,
    add: (AddAsk) -> Unit = {},
): List<List<ActionRow>> = when (tab) {
    ActionsTab.Add -> listOf(
        ADD_ROWS.map { (name, ask) -> ActionRow.Plain(name) { add(ask) } },
        listOf(
            ActionRow.Plain("Cut") { vm.cut() },
            ActionRow.Plain("Copy") { vm.copy() },
            ActionRow.Plain("Copy canvas") { vm.copyAll() },
            ActionRow.Plain("Paste", enabled = vm.clipboard != null) { vm.paste() },
        ),
    )
    ActionsTab.Canvas -> {
        // read again whenever the canvas changes (a switch turned)
        val assist = vm.animation
        val guide = vm.guide?.on == true
        listOf(
            listOf(ActionRow.Plain("Crop & Resize") { vm.beginCrop() }),
            listOf(
                ActionRow.Switch("Animation Assist", assist != null && !assist.pages) { vm.setAnimationAssist(it) },
                ActionRow.Switch("Page Assist", assist?.pages == true) { vm.setPageAssist(it) },
                ActionRow.Switch("Drawing Guide", guide) { vm.setGuideOn(it) },
                ActionRow.Plain("Edit Drawing Guide", enabled = guide) { vm.openGuideEditor() },
            ),
            listOf(ActionRow.Switch("Reference", vm.reference.on) { vm.reference.changeOn(it) }),
            listOf(
                ActionRow.Plain("Flip horizontal") { session?.flipCanvas(true); vm.changed() },
                ActionRow.Plain("Flip vertical") { session?.flipCanvas(false); vm.changed() },
            ),
            listOf(ActionRow.Plain("Canvas information") { vm.openCanvasInfo() }),
        )
    }
    ActionsTab.Share -> SHARE_SECTIONS.map { (header, rows) ->
        listOf<ActionRow>(ActionRow.Header(header)) + rows.map { row -> ActionRow.Plain(row.label) { shareRow(vm, session, row) } }
    }
    ActionsTab.Video -> listOf(
        listOf(ActionRow.Plain("Time-lapse Replay") { vm.openReplay() }),
        listOf(ActionRow.Switch("Time-lapse Recording", vm.timeLapse.recording) { vm.setTimeLapseRecording(it) }),
        listOf(ActionRow.Plain("Export time-lapse video", enabled = vm.timeLapse.count() > 0) { askTimeLapseLength(vm, session) }),
    )
    ActionsTab.Prefs -> listOfNotNull(
        listOf(
            ActionRow.Switch("Light interface", vm.lightInterface) { vm.changeLightInterface(it) },
            ActionRow.Switch("Right-hand interface", vm.rightHanded) { vm.changeRightHanded(it) },
            ActionRow.Switch("Brush Pressure Slider", vm.pressureSlider) { vm.changePressureSlider(it) },
            ActionRow.Value("Brush scaling", if (vm.brushOnScreen) "Screen" else "Canvas") { vm.brushScalingOpen = true },
        ),
        listOf(ActionRow.Switch("Project canvas", vm.projectCanvas) { vm.changeProjectCanvas(it) }, ActionRow.Switch("QuickMenu", vm.quickMenu) { vm.changeQuickMenu(it) }),
        listOf(ActionRow.Switch("Brush cursor", vm.brushCursor) { vm.changeBrushCursor(it) }),
        listOf(
            ActionRow.Slider("Stabilisation", vm.stabilisation) { vm.changeInput(stabilisation = it) },
            ActionRow.Slider("Motion Filtering", vm.motionFiltering) { vm.changeInput(motion = it) },
            ActionRow.Slider("Motion Filtering Expression", vm.motionExpression) { vm.changeInput(expression = it) },
        ),
        listOf(ActionRow.Switch("Tip Attachment", vm.tipAttached) { vm.changeInput(tip = it) }),
        listOf(ActionRow.Plain("Delays & Timers") { vm.delaysOpen = true }),
        // an app carrying the full interface too: the switch to it, the artwork open taken along
        switchInterface?.let { to ->
            listOf(ActionRow.Choice("Interface", INTERFACE_CHOICES, INTERFACE_SHOWN) { if (interfaceSwitchPicked(it)) vm.leaveForSwitch(to) })
        },
    )
    ActionsTab.Help -> listOf(
        listOf(ActionRow.Plain("Restore brush libraries") { session?.restoreShippedBrushes(); vm.changed() }),
        listOf(ActionRow.Plain("Community"), ActionRow.Plain("Handbook"), ActionRow.Plain("Advanced settings")),
    )
}

private val ACTIONS_ICONS = listOf(PcIcons.TabAdd, PcIcons.TabCanvas, PcIcons.TabShare, PcIcons.TabVideo, PcIcons.TabPrefs, PcIcons.TabHelp)

/** Actions: its title, the six tabs across, and the chosen tab's rows in grouped cards. */
@Composable
fun ActionsSheet(vm: PocketViewModel, session: CanvasSession) {
    val c = LocalPocketColors.current
    var detent by remember { mutableStateOf(Detent.Half) }
    var tab by remember { mutableStateOf(ActionsTab.Add) }
    // Add's pickers and the camera: what comes back goes on a new layer
    val context = LocalContext.current
    val pickFile = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri -> uri?.let { vm.insertPicture(it) } }
    val pickPhoto = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri -> uri?.let { vm.insertPicture(it) } }
    val photo = remember { runCatching { cameraUri(context) }.getOrNull() }
    val takePhoto = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { taken -> if (taken) photo?.let { vm.insertPicture(it) } }
    fun add(ask: AddAsk) {
        when (ask) {
            AddAsk.Document -> runCatching { pickFile.launch(ADD_FILE_TYPES.toTypedArray()) }
            AddAsk.Photos -> runCatching { pickPhoto.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) }
            AddAsk.Camera -> if (photo == null || runCatching { takePhoto.launch(photo) }.isFailure) vm.say("Take a photo", "no camera app is available")
            AddAsk.Text -> vm.addText()
        }
    }
    PocketSheet(detent, { detent = it }, { vm.open(null) }) {
        SheetHeader("Actions", titleX = PocketSize.SheetTitleInset) { RoundButton(PcIcons.MenuPhoto, "Insert a photo") { addAsk("Insert a photo")?.let { add(it) } } }
        BoxWithConstraints(Modifier.fillMaxWidth()) {
        val pitch = spreadPitch(maxWidth, 16.dp, PocketSize.ActionsTabWidth, ActionsTab.entries.size, PocketSize.ActionsTabPitch)
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(pitch - PocketSize.ActionsTabWidth)) {
            ActionsTab.entries.forEachIndexed { i, t ->
                Column(
                    Modifier.size(PocketSize.ActionsTabWidth, PocketSize.ActionsTabHeight).clip(SmoothCornerShape(12.dp))
                        .background(if (t == tab) c.tabSelected else Color.Transparent).clickable { tab = t },
                    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
                ) {
                    Icon(ACTIONS_ICONS[i], t.label, Modifier.size(28.dp), tint = if (t == tab) c.accent else c.glyph)
                    Text(t.label, color = if (t == tab) c.accent else c.rowText, fontSize = 11.sp)
                }
            }
        }
        }
        Spacer(Modifier.height(8.dp))
        Column(Modifier.verticalScroll(rememberScrollState())) {
            for (group in actionGroups(tab, vm, session, LocalInterfaceSwitch.current) { add(it) }) {
                (group.firstOrNull() as? ActionRow.Header)?.let { SectionHeader(it.name) }
                RowGroup {
                    for (row in group) {
                        when (row) {
                            is ActionRow.Header -> {}
                            is ActionRow.Plain -> GroupRow(row.name, enabled = row.enabled, onClick = { row.act(); vm.changed() })
                            is ActionRow.Switch -> GroupRow(row.name) { PocketSwitch(row.on) { row.change(it) } }
                            is ActionRow.Value -> GroupRow(row.name, onClick = row.act) { Text(row.value, color = c.accent, fontSize = 17.sp) }
                            is ActionRow.Slider -> Box(Modifier.padding(horizontal = 16.dp, vertical = 2.dp)) {
                                SliderRow(row.name, row.value, width = Dp.Unspecified) { row.change(it) }
                            }
                            is ActionRow.Choice -> ChoiceRow(row)
                        }
                    }
                }
            }
        }
    }
}
