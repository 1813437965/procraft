package io.github.artcraftandroid.procraftpocket

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import io.github.artcraftandroid.procraft.core.ToolKind
import io.github.artcraftandroid.procraft.ui.PcIcons

/** The canvas: the artwork under the tool cluster, the side bar, the message bar and the open panel. */
@Composable
fun PocketCanvas(vm: PocketViewModel) {
    BackHandler { vm.back() }
    val session = vm.session ?: return
    val c = LocalPocketColors.current
    BoxWithConstraints(Modifier.fillMaxSize().background(c.gallery)) {
        key(session) {
            AndroidView(
                factory = { ctx ->
                    PocketCanvasView(ctx, session).also { v ->
                        v.onStep = { name, verb -> vm.step(name, verb) }
                        v.onUndo = { vm.undo() }
                        v.onChanged = { vm.changed(lapse = !v.touching) }
                        v.onShown = { vm.timeLapse.recordFirst() }
                        v.onCopyPaste = { vm.copyPasteOpen = true }
                        v.onTextLayer = { vm.askRasterize() }
                        v.onPick = { x, y -> vm.pickAt(x, y) }
                        v.onPickEnd = { taken -> if (taken) vm.finishPick() else vm.cancelPick() }
                        v.onTouched = { vm.followTouch() }
                        v.onCursor = { x, y, r -> vm.showCursor(x, y, r, v.resources.displayMetrics.density) }
                        v.quickMenuOn = { vm.quickMenu }
                        v.onDoubleTap = { vm.openQuickMenu() }
                        v.onViewMoved = { vm.refreshView() }
                        v.onViewSettles = { vm.followView() }
                        v.onGuide = { vm.guideTouched() }
                        v.onGuideNode = { point, x, y -> vm.guideNodeTapped(point, x, y) }
                        v.onTransformMoved = { vm.showTransform(it) }
                        v.onTransformHeld = { handle, x, y -> vm.holdTransform(handle, x, y) }
                        v.onTransformLetGo = { handle, x, y -> vm.letGoTransform(handle, x, y) }
                        v.transforming = { vm.transformBox != null }
                    }
                },
                modifier = Modifier.fillMaxSize(),
                onRelease = {
                    it.finish()
                    vm.canvasReleased()
                },
            )
        }
        ProjectCanvas(vm.projectCanvas, session)
        if (vm.quick.open) QuickMenuLayer(vm)
        GuideOverlay(vm)
        TransformOverlay(vm)
        // text being edited takes the touches on the canvas (its box, a tap outside to end it)
        TextEditLayer(vm)
        // a touch on the canvas closes the panel over it and goes no further (it paints nothing)
        if (closesAtCanvasTouch(vm.panel)) {
            Box(
                Modifier.fillMaxSize().pointerInput(Unit) {
                    awaitEachGesture {
                        awaitFirstDown(requireUnconsumed = false).consume()
                        vm.open(null)
                    }
                },
            )
        }
        val landscape = maxWidth > maxHeight
        val insets = WindowInsets.safeDrawing.asPaddingValues()
        val dir = LocalLayoutDirection.current
        val safeTop = insets.calculateTopPadding()
        val safeStart = insets.calculateStartPadding(dir)
        val panel = vm.panel
        val cropping = vm.crop != null
        val (clusterX, clusterY) = clusterOrigin(landscape, safeStart, safeTop)
        val showCluster = panel != Panel.Studio && !cropping && !vm.guideEditing && !vm.replaying
        val sliders = if (panel != Panel.Colours && showCluster && !vm.text.editing) sideSliderSpots(maxWidth, maxHeight, landscape, safeStart, vm.rightHanded, vm.pressureSlider) else emptyList()
        // what Auto-hide Interface steps aside, in window pixels
        val density = LocalDensity.current.density
        val edges = barEdges(if (showCluster) clusterX to clusterY else null, vm.clusterExpanded, sliders).map { it.scaled(density) }
        SideEffect { vm.barEdges = edges }
        val shown by animateFloatAsState(if (vm.barsHidden) 0f else 1f, tween(BARS_FADE_MS), label = "bars")
        if (shown > 0f) {
            Box(Modifier.fillMaxSize().graphicsLayer { alpha = shown }) {
                SideBar(vm, sliders)
                if (showCluster) ToolCluster(vm, Modifier.offset(clusterX, clusterY))
            }
        }
        if (showCluster) {
            MessageBar(vm.message, Modifier.fillMaxWidth().offset(y = clusterY + if (vm.clusterExpanded) PocketSize.MessageTopExpanded else PocketSize.MessageTopCollapsed))
        }
        if (assistBarShown(panel, cropping, vm.guideEditing) && !vm.text.editing) AssistBar(vm)
        QuickShapeBar(vm)
        if (!cropping && !vm.guideEditing) ReferenceWindow(vm)
        if (cropping) CropOverlay(vm)
        GuideEditor(vm)
        if (panel != null) PocketPanel(vm, panel)
        TextStyleSheet(vm)
        if (panel == Panel.Actions && vm.delaysOpen) DelaysSheet(vm)
        if (panel == Panel.Actions && vm.brushScalingOpen) BrushScalingMenu(vm)
        vm.picking?.let { EyedropperRing(it, vm) }
        if (vm.copyPasteOpen) CopyPastePanel(vm)
        if (vm.canvasInfoOpen) CanvasInfoPage(vm, session)
        if (vm.replaying) TimeLapseReplay(vm)
        // Share: an animated export's screen, the PDF quality dialog and the Exporting card over them
        vm.exports.animated?.let { AnimatedExportScreen(vm, session, it) }
        vm.exports.pdfFor?.let { PdfQualityDialog(vm, session, it) }
        vm.exports.progress?.let { ExportingCard(vm, it) }
        // a menu and the alert asking before something goes, over everything
        vm.menu?.let { MenuLayer(it) { vm.menu = null } }
        vm.alert?.let { AlertLayer(it) { vm.alert = null } }
    }
}

/** How long the cluster and the side bar take to step aside and come back. */
private const val BARS_FADE_MS = 200

/**
 * The tool cluster: Paint and More, or (expanded) the tools, Layers and the colour over the panels.
 * More expands it; a swipe down on it expands it too, a swipe up collapses it.
 */
@Composable
fun ToolCluster(vm: PocketViewModel, modifier: Modifier = Modifier) {
    val c = LocalPocketColors.current
    val rev = vm.revision
    val expanded = vm.clusterExpanded
    val (w, h) = clusterSize(expanded)
    val shape = SmoothCornerShape(PocketSize.ClusterRowHeight / 2)
    val tool = remember(rev) { vm.tool() }
    Box(
        modifier.size(w, h).clip(shape).background(c.capsule).border(PocketSize.ClusterEdge, c.capsuleEdge, shape)
            .pointerInput(Unit) {
                var dragged = 0f
                detectVerticalDragGestures(
                    onDragStart = { dragged = 0f },
                    onDragEnd = { clusterSwipe(dragged / density)?.let { vm.clusterExpanded = it } },
                ) { _, dy -> dragged += dy }
            },
    ) {
        for (slot in clusterSlots(expanded)) {
            Box(Modifier.offset(slot.x, slot.y).size(slot.size).clickable { tap(vm, slot.button) }, contentAlignment = Alignment.Center) {
                ClusterGlyph(vm, slot.button, tool, rev, c)
            }
        }
    }
}

/** What a vertical swipe of [points] on the cluster does: down expands it, up collapses it; a short one, nothing. */
fun clusterSwipe(points: Float): Boolean? = when {
    points >= SWIPE_POINTS -> true
    points <= -SWIPE_POINTS -> false
    else -> null
}

private const val SWIPE_POINTS = 12f

private fun tap(vm: PocketViewModel, b: ClusterButton) {
    when (b) {
        ClusterButton.Paint -> vm.tapTool(if (vm.clusterExpanded) ToolKind.PAINT else vm.tool())
        ClusterButton.Smudge -> vm.tapTool(ToolKind.SMUDGE)
        ClusterButton.Erase -> vm.tapTool(ToolKind.ERASE)
        ClusterButton.Layers -> vm.toggle(Panel.Layers)
        ClusterButton.Colour -> vm.toggle(Panel.Colours)
        ClusterButton.Gallery -> {
            vm.open(null)
            vm.back()
        }
        ClusterButton.Actions -> vm.toggle(Panel.Actions)
        ClusterButton.Adjustments -> vm.toggle(Panel.Adjustments)
        ClusterButton.Selection -> vm.toggle(Panel.Selection)
        ClusterButton.Transform -> vm.toggle(Panel.Transform)
        ClusterButton.More -> vm.clusterExpanded = true
    }
}

/**
 * Whether a touch on the canvas closes [panel] rather than reaching the canvas: the brush library,
 * Layers, Colours and Actions do; the tools' own sheets (Adjustments, Selection, Transform) work
 * on the canvas, and the studio covers it.
 */
fun closesAtCanvasTouch(panel: Panel?): Boolean =
    panel == Panel.Brushes || panel == Panel.Layers || panel == Panel.Colours || panel == Panel.Actions

/**
 * Whether Animation (or Page) Assist's bar shows: not while a tool works on the current layer
 * from a card at the foot, where the bar would lie under it (Adjustments, Selection, Transform,
 * Crop & Resize, the Drawing Guide's editor), nor its frames be chosen meanwhile.
 */
fun assistBarShown(panel: Panel?, cropping: Boolean, guideEditing: Boolean): Boolean =
    !cropping && !guideEditing && panel != Panel.Adjustments && panel != Panel.Selection && panel != Panel.Transform

/** Which panel a cluster button opens, if it opens one. */
fun panelOf(b: ClusterButton): Panel? = when (b) {
    ClusterButton.Layers -> Panel.Layers
    ClusterButton.Colour -> Panel.Colours
    ClusterButton.Actions -> Panel.Actions
    ClusterButton.Adjustments -> Panel.Adjustments
    ClusterButton.Selection -> Panel.Selection
    ClusterButton.Transform -> Panel.Transform
    else -> null
}

/**
 * A tool's button is lit while it is the tool; a panel's while it is open (the brush panels light
 * their tool). Paint goes out while a snapped shape's nodes are edited ([shapeEditing]). While
 * Clone is open ([cloning]) strokes copy with Clone's own brush whatever the tool: Paint shows
 * Clone's glyph lit, and Smudge and Erase stay out.
 */
fun lit(b: ClusterButton, tool: ToolKind, panel: Panel?, expanded: Boolean, shapeEditing: Boolean = false, cloning: Boolean = false): Boolean = when (b) {
    ClusterButton.Paint -> cloning || !shapeEditing && (if (expanded) tool == ToolKind.PAINT else true)
    ClusterButton.Smudge -> !cloning && tool == ToolKind.SMUDGE
    ClusterButton.Erase -> !cloning && tool == ToolKind.ERASE
    else -> panel != null && panelOf(b) == panel
}

@Composable
private fun ClusterGlyph(vm: PocketViewModel, b: ClusterButton, tool: ToolKind, rev: Int, c: PocketColors) {
    when (b) {
        ClusterButton.Colour -> {
            val rgb = remember(rev) { vm.session?.color() ?: listOf(0f, 0.467f, 1f) }
            Box(Modifier.size(PocketSize.ColourRing).border(PocketSize.ColourRingWidth, c.glyphDim, CircleShape), contentAlignment = Alignment.Center) {
                Box(Modifier.size(PocketSize.ColourWell).clip(CircleShape).background(Color(rgb[0], rgb[1], rgb[2])))
            }
        }
        ClusterButton.More -> Row(horizontalArrangement = Arrangement.spacedBy(PocketSize.MoreDotPitch - PocketSize.MoreDot)) {
            repeat(3) { Box(Modifier.size(PocketSize.MoreDot).clip(CircleShape).background(c.glyphDim)) }
        }
        else -> {
            val cloning = b == ClusterButton.Paint && vm.cloning
            val on = lit(b, tool, vm.panel, vm.clusterExpanded, vm.shapeEditing, vm.cloning)
            val shown = if (b == ClusterButton.Paint && !vm.clusterExpanded) toolButton(tool) else b
            val firstRow = b.ordinal <= ClusterButton.Colour.ordinal
            if (on) {
                Box(Modifier.size(PocketSize.ActiveDisc).clip(CircleShape).background(c.accent))
            } else if (hasWell(b)) {
                Box(Modifier.size(PocketSize.ClusterWell).clip(CircleShape).background(c.capsuleWell))
            }
            val nudge = if (b == ClusterButton.Gallery) PocketSize.ChevronNudge else 0.dp
            Icon(
                clusterGlyph(b, shown, cloning), b.name, Modifier.offset(x = nudge).requiredSize(clusterGlyphBox(shown, on)),
                tint = if (on) c.onAccent else if (firstRow) c.glyph else c.glyphDim,
            )
        }
    }
}

/** Whether [b]'s glyph sits in a round well: the second row's panels, not the gallery's chevron. */
fun hasWell(b: ClusterButton): Boolean =
    b == ClusterButton.Actions || b == ClusterButton.Adjustments || b == ClusterButton.Selection || b == ClusterButton.Transform

/** The tool's own button. */
fun toolButton(t: ToolKind): ClusterButton = when (t) {
    ToolKind.PAINT -> ClusterButton.Paint
    ToolKind.SMUDGE -> ClusterButton.Smudge
    ToolKind.ERASE -> ClusterButton.Erase
}

/** The glyph button [b] shows as [shown] (the collapsed Paint shows the tool's): Paint shows Clone's while it is open ([cloning]). */
internal fun clusterGlyph(b: ClusterButton, shown: ClusterButton, cloning: Boolean): ImageVector =
    if (b == ClusterButton.Paint && cloning) PcIcons.AdjustClone else glyphOf(shown)

/** The glyph [b] shows. */
internal fun glyphOf(b: ClusterButton): ImageVector = when (b) {
    ClusterButton.Paint -> PcIcons.Brush
    ClusterButton.Smudge -> PcIcons.Smudge
    ClusterButton.Erase -> PocketGlyphs.Erase
    ClusterButton.Layers -> PcIcons.Layers
    ClusterButton.Gallery -> PcIcons.ChevronLeft
    ClusterButton.Actions -> PcIcons.Actions
    ClusterButton.Adjustments -> PcIcons.Adjustments
    ClusterButton.Selection -> PcIcons.Selection
    ClusterButton.Transform -> PcIcons.Transform
    ClusterButton.Colour, ClusterButton.More -> PcIcons.More
}

/**
 * The side bar at [spots] ([sideSliderSpots]): the brush's size over its Pressure. Dragging a
 * thumb shows a card beside the bar: "Size N%" or "Pressure N%", a "+" and the tip at its size.
 */
@Composable
private fun SideBar(vm: PocketViewModel, spots: List<Pair<Dp, Dp>>) {
    if (spots.isEmpty()) return
    val (size, pressure) = remember(vm.revision) { vm.sliders() }
    var dragging by remember { mutableStateOf<Int?>(null) }
    SideSlider(size, dragging == 0, Modifier.offset(spots[0].first, spots[0].second), "Brush Size Slider", { dragging = if (it) 0 else null }) { vm.setSize(it) }
    spots.getOrNull(1)?.let { (x, y) ->
        SideSlider(pressure, dragging == 1, Modifier.offset(x, y), "Brush Pressure Slider", { dragging = if (it) 1 else null }) { vm.setPressure(it) }
    }
    val which = dragging ?: return
    val spot = spots.getOrNull(which) ?: return
    val (cx, cy) = sliderCardSpot(spot, which, vm.rightHanded)
    val title = if (which == 0) "Size" to sizePercent(size) else "Pressure" to pressurePercent(pressure)
    SliderCard(title, remember(vm.revision) { vm.tipOnScreen() }, Modifier.offset(cx, cy))
}

/** The side bar's drag card: its title and value, a "+", and the brush's tip [tip] across, centred. */
@Composable
private fun SliderCard(title: Pair<String, Int>, tip: Dp, modifier: Modifier) {
    val c = LocalPocketColors.current
    val s = SliderCardSize
    val light = c.light
    val shape = SmoothCornerShape(s.Corner)
    val dark = SliderCardDark
    val ink = if (light) Color(0xFF393939) else dark.Ink
    Box(
        modifier.size(s.Side).clip(shape).background(if (light) Color(0xFFF3F3F3) else dark.Card)
            .border(if (light) 1.dp else dark.RimWidth, if (light) Color(0xFF9C9D9C) else dark.Rim, shape),
    ) {
        Text(
            buildAnnotatedString {
                withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append(title.first) }
                append(" ${title.second}%")
            },
            Modifier.offset(s.TitleX, s.TitleCapTop - 5.dp), color = ink, fontSize = s.TitleSize.sp, maxLines = 1,
        )
        androidx.compose.foundation.Canvas(Modifier.align(Alignment.TopEnd).padding(top = s.PlusTop, end = s.PlusRight).size(s.PlusSide)) {
            val w = s.PlusStroke.toPx()
            val plus = if (light) Color.Black else dark.Ink
            drawLine(plus, androidx.compose.ui.geometry.Offset(size.width / 2, 0f), androidx.compose.ui.geometry.Offset(size.width / 2, size.height), w)
            drawLine(plus, androidx.compose.ui.geometry.Offset(0f, size.height / 2), androidx.compose.ui.geometry.Offset(size.width, size.height / 2), w)
        }
        Box(Modifier.align(Alignment.Center).size(tip.coerceIn(2.dp, s.TipMost)).clip(CircleShape).background(if (light) Color(0xFF1E1E1E) else dark.Tip))
    }
}

/**
 * One of the side bar's upright sliders: a capsule with a round thumb, the top its most; dragged,
 * the thumb grows into a glass circle. A drag moves the thumb by the finger's movement once it has
 * gone [SideSliderSlop] (a shorter one changes nothing and shows no card), not to the finger. In
 * the dark interface both are see-through ([SideSliderDark], [drawDarkSideSlider]).
 */
@Composable
private fun SideSlider(value: Float, dragged: Boolean, modifier: Modifier, name: String, onDrag: (Boolean) -> Unit, onChange: (Float) -> Unit) {
    val c = LocalPocketColors.current
    val pad = (PocketSize.SliderWidth - PocketSize.SliderThumb) / 2
    val travel = PocketSize.SliderHeight - PocketSize.SliderThumb - pad * 2
    val now by rememberUpdatedState(value)
    val centre = pad + PocketSize.SliderThumb / 2 + travel * (1f - value.coerceIn(0f, 1f))
    val thumb = if (dragged) SliderCardSize.DragThumb else PocketSize.SliderThumb
    Box(modifier.size(PocketSize.SliderWidth, PocketSize.SliderHeight)) {
        Box(
            Modifier.fillMaxSize()
                .then(
                    if (c.light) Modifier.shadow(3.dp, CircleShape).clip(CircleShape).background(c.sliderTrack)
                    else Modifier.drawBehind { drawDarkSideSlider(centre.toPx(), thumb.toPx()) },
                )
                .pointerInput(name) {
                    val span = (size.height - (pad * 2 + PocketSize.SliderThumb).toPx()).coerceAtLeast(1f)
                    val slop = SideSliderSlop.toPx()
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        val from = now
                        var anchor: Float? = null
                        try {
                            while (true) {
                                val ev = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                                if (!ev.pressed) break
                                val dy = ev.position.y - down.position.y
                                if (anchor == null) anchor = sliderAnchor(dy, slop)?.also { onDrag(true) }
                                anchor?.let { onChange(sliderDragged(from, dy, it, span)); ev.consume() }
                            }
                        } finally {
                            if (anchor != null) onDrag(false)
                        }
                    }
                },
        )
        if (c.light) {
            Box(
                Modifier.offset((PocketSize.SliderWidth - thumb) / 2, centre - thumb / 2).requiredSize(thumb).shadow(2.dp, CircleShape).clip(CircleShape)
                    .background(if (dragged) Color(0xFFEFF2F3) else c.sliderThumb)
                    .then(if (dragged) Modifier.border(1.dp, Color.White, CircleShape) else Modifier),
            )
        }
    }
}

/**
 * The dark side bar on a slider's box, its thumb [thumbSide] across centred [thumbCentre] down:
 * each see-through layer of [SideSliderDark] straight over what lies behind. The capsule's soft
 * shadow outside it, the capsule and its light edge cut away under the thumb, the thumb's shadow
 * on them, then the thumb and its hairline.
 */
private fun DrawScope.drawDarkSideSlider(thumbCentre: Float, thumbSide: Float) {
    val d = SideSliderDark
    val w = size.width
    val h = size.height
    val r = w / 2
    val capsule = Path().apply { addRoundRect(RoundRect(0f, 0f, w, h, CornerRadius(r))) }
    clipPath(capsule, ClipOp.Difference) {
        val fall = d.ShadowFall.toPx()
        val drop = Offset(d.ShadowDropX.toPx(), d.ShadowDropY.toPx())
        val alphas = shadowLayers(d.Shadow, 8)
        alphas.forEachIndexed { i, a ->
            val e = fall * (i + 1) / alphas.size
            drawRoundRect(Color.Black.copy(alpha = a), drop - Offset(e, e), Size(w + 2 * e, h + 2 * e), CornerRadius(r + e))
        }
    }
    val centre = Offset(w / 2, thumbCentre)
    val radius = thumbSide / 2
    val thumb = Path().apply { addOval(Rect(centre, radius)) }
    clipPath(thumb, ClipOp.Difference) {
        val rim = d.RimWidth.toPx()
        drawRoundRect(d.Track, Offset(rim, rim), Size(w - 2 * rim, h - 2 * rim), CornerRadius(r - rim))
        drawRoundRect(d.Rim, Offset(rim / 2, rim / 2), Size(w - rim, h - rim), CornerRadius(r - rim / 2), style = Stroke(rim))
        val fall = d.ThumbShadowFall.toPx()
        val below = centre + Offset(0f, d.ThumbShadowDrop.toPx())
        val alphas = shadowLayers(d.ThumbShadow, 6)
        alphas.forEachIndexed { i, a -> drawCircle(Color.Black.copy(alpha = a), radius + fall * (i + 1) / alphas.size, below) }
    }
    val hair = d.ThumbRimWidth.toPx()
    drawCircle(d.Thumb, radius - hair, centre)
    drawCircle(d.ThumbRim, radius - hair / 2, centre, style = Stroke(hair))
}

/** The message bar: what was undone or redone, a bold verb then its name, in a capsule centred at the top. */
@Composable
internal fun MessageBar(message: Pair<String, String>?, modifier: Modifier) {
    val c = LocalPocketColors.current
    val m = message ?: return
    Box(modifier, contentAlignment = Alignment.TopCenter) {
        Box(Modifier.height(PocketSize.MessageHeight).clip(CircleShape).background(c.message).padding(horizontal = 18.dp), contentAlignment = Alignment.Center) {
            Text(
                buildAnnotatedString {
                    withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append(m.first) }
                    append("  ")
                    append(m.second)
                },
                color = c.messageText, fontSize = 15.sp,
            )
        }
    }
}
