package io.github.artcraftandroid.procraftpocket

import android.content.Context
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.sp

/**
 * The colours of Pocket's interface, by what they colour. Two sets: [PocketDark], the default,
 * and [PocketLight], picked in Actions › Prefs (Light interface).
 */
data class PocketColors(
    val light: Boolean,
    // the gallery
    val gallery: Color,
    val galleryTitle: Color,
    val galleryName: Color,
    val gallerySize: Color,
    /** The gallery's floating toolbar and its round button. */
    val glass: Color,
    // the canvas's tool cluster, side bar and message bar
    val capsule: Color,
    val capsuleEdge: Color,
    /** The tools' glyphs (the cluster's first row). */
    val glyph: Color,
    /** The panels' glyphs (the second row) and the colour well's ring. */
    val glyphDim: Color,
    /** The round wells behind the second row's panel glyphs (not the gallery's chevron). */
    val capsuleWell: Color,
    val accent: Color,
    val onAccent: Color,
    val sliderTrack: Color,
    val sliderThumb: Color,
    val message: Color,
    val messageText: Color,
    // the sheets
    val sheet: Color,
    val layersSheet: Color,
    val coloursSheet: Color,
    val grabber: Color,
    /** What a sheet that holds the screen lays over the rest. */
    val dim: Color,
    val title: Color,
    /** A grouped card's rows (lists, Actions, Adjustments). */
    val row: Color,
    /** A layer's row. */
    val layerRow: Color,
    val rowText: Color,
    val secondaryText: Color,
    val tabSelected: Color,
    val field: Color,
    val pill: Color,
    val thumb: Color,
    val track: Color,
    val switchOff: Color,
    val danger: Color,
    /** A sheet's round buttons (Add, More, Done-less corners). */
    val roundButton: Color,
    /** A panel floating over the canvas (Copy & Paste). */
    val popup: Color,
)

/** The phone's own light interface, as measured (the captures' readings, Display P3 as stored). */
val PocketLight = PocketColors(
    light = true,
    gallery = Color(0xFFEFEFEF),
    galleryTitle = Color(0xFF000000),
    galleryName = Color(0xFF353535),
    gallerySize = Color(0xFF656665),
    glass = Color(0xFFFEFEFE),
    capsule = Color(0xFFF8F8F8),
    capsuleEdge = Color(0xFFDADADA),
    glyph = Color(0xFF323232),
    glyphDim = Color(0xFF686968),
    capsuleWell = Color(0xFFFAFAFA),
    accent = Color(0xFF0A8BFD),
    onAccent = Color(0xFFFFFFFF),
    sliderTrack = Color(0xFFFAFAFA),
    sliderThumb = Color(0xFFFEFEFE),
    message = Color(0xFFEBEBEB),
    messageText = Color(0xFF222222),
    sheet = Color(0xFFFBFBFB),
    layersSheet = Color(0xFFF8F8F8),
    coloursSheet = Color(0xFFF6F6F6),
    grabber = Color(0xFFC8C8C8),
    // #EFEFEF under it reads #BABABA
    dim = Color(0x38000000),
    title = Color(0xFF000000),
    row = Color(0xFFEEEEEE),
    layerRow = Color(0xFFE9E9E9),
    rowText = Color(0xFF565756),
    secondaryText = Color(0xFF656665),
    tabSelected = Color(0xFFD0D0D0),
    field = Color(0xFFF3F3F3),
    pill = Color(0xFFEEEEEE),
    thumb = Color(0xFFDBDBDB),
    // not measured on the phone: the tablet's light interface's
    track = Color(0xFFBEBEBE),
    switchOff = Color(0xFFA9A8AC),
    danger = Color(0xFFD93A3D),
    roundButton = Color(0xFFFFFFFF),
    popup = Color(0xFFF5F9FB),
)

/**
 * The dark interface, Pocket's default: the tablet app's dark colours (its interface theme's dark
 * values, named in [DarkFromTablet]) on the phone's layout; the gallery's words and the side bar as
 * the phone's own dark interface draws them ([DarkFromPhone]).
 */
val PocketDark = PocketColors(
    light = false,
    gallery = Color(0xFF212121),
    galleryTitle = Color(0xFFEFEFEF),
    galleryName = Color(0xFFA8A8A8),
    gallerySize = Color(0xFF656665),
    glass = Color(0xFF1C1C1C),
    capsule = Color(0xFF1C1C1C),
    capsuleEdge = Color(0xFF393939),
    glyph = Color(0xFFC7C7C7),
    glyphDim = Color(0xFF969696),
    capsuleWell = Color(0xFF141414),
    accent = Color(0xFF0076FD),
    onAccent = Color(0xFFFFFFFF),
    // the phone's own dark side bar (see-through, not the tablet's)
    sliderTrack = SideSliderDark.Track,
    sliderThumb = SideSliderDark.Thumb,
    message = Color(0xFF606060),
    messageText = Color(0xFFB5B5B5),
    sheet = Color(0xFF383838),
    layersSheet = Color(0xFF383838),
    // the phone's own dark Colours sheet (as History's slots and Clear stand on it)
    coloursSheet = Color(0xFF252525),
    grabber = Color(0x7AC6C6C6),
    dim = Color(0x38000000),
    title = Color(0xFFC7C7C7),
    row = Color(0xFF303030),
    layerRow = Color(0xFF303030),
    rowText = Color(0xFFA8A8A8),
    secondaryText = Color(0x99FFFFFF),
    tabSelected = Color(0xFF4B4B4B),
    field = Color(0xFF4B4B4B),
    pill = Color(0xFF3A3A3A),
    thumb = Color(0xFF4F4F4F),
    track = Color(0xFF414141),
    switchOff = Color(0xFF747377),
    danger = Color(0xFFE84F51),
    roundButton = Color(0xFF4C4C4C),
    popup = Color(0xFF383838),
)

/**
 * The dark colours measured on the phone's own dark interface (its Light interface off): the
 * wordmark and an open stack's title and chevron, the names, and the size and count lines in the
 * gallery; the side bar's see-through capsule and thumb ([SideSliderDark]); the Colours sheet.
 */
val DarkFromPhone = mapOf(
    "galleryTitle" to 0xFFEFEFEF, "galleryName" to 0xFFA8A8A8, "gallerySize" to 0xFF656665,
    "sliderTrack" to 0x47454545L, "sliderThumb" to 0x409C9C9CL, "coloursSheet" to 0xFF252525,
)

/**
 * Which of the tablet theme's colours each dark one is (Pocket's name to the tablet's), so a
 * test can hold the two to the same values.
 */
val DarkFromTablet = mapOf(
    "gallery" to "GalleryBackground", "glass" to "Capsule", "capsule" to "Capsule", "capsuleEdge" to "CapsuleEdge",
    "glyph" to "BarGlyph", "glyphDim" to "ActionGlyph", "capsuleWell" to "ActionDisc",
    "message" to "MessageBar", "messageText" to "MessageText", "sheet" to "PopoverFill", "layersSheet" to "PopoverFill",
    "grabber" to "Grabber", "dim" to "PopoverShadow", "title" to "PanelTitle",
    "row" to "Row", "layerRow" to "Row", "rowText" to "ActionsRow", "secondaryText" to "TextDim",
    "tabSelected" to "HexField", "field" to "HexField", "pill" to "ModelButton", "thumb" to "ThumbBackground",
    "track" to "SlideTrack", "switchOff" to "SwitchOff", "danger" to "MenuDanger", "roundButton" to "ChevronDisc",
    "popup" to "PopoverFill",
)

/** Every colour of [this] by its name (as [DarkFromTablet] names them). */
fun PocketColors.named(): Map<String, Color> = mapOf(
    "gallery" to gallery,
    "galleryTitle" to galleryTitle,
    "galleryName" to galleryName,
    "gallerySize" to gallerySize,
    "glass" to glass,
    "capsule" to capsule,
    "capsuleEdge" to capsuleEdge,
    "glyph" to glyph,
    "glyphDim" to glyphDim,
    "capsuleWell" to capsuleWell,
    "accent" to accent,
    "onAccent" to onAccent,
    "sliderTrack" to sliderTrack,
    "sliderThumb" to sliderThumb,
    "message" to message,
    "messageText" to messageText,
    "sheet" to sheet,
    "layersSheet" to layersSheet,
    "coloursSheet" to coloursSheet,
    "grabber" to grabber,
    "dim" to dim,
    "title" to title,
    "row" to row,
    "layerRow" to layerRow,
    "rowText" to rowText,
    "secondaryText" to secondaryText,
    "tabSelected" to tabSelected,
    "field" to field,
    "pill" to pill,
    "thumb" to thumb,
    "track" to track,
    "switchOff" to switchOff,
    "danger" to danger,
    "roundButton" to roundButton,
    "popup" to popup,
)

/** The colours as the interface is now. */
val LocalPocketColors = staticCompositionLocalOf { PocketDark }

/** The colours for the light interface on or off. */
fun pocketColors(light: Boolean): PocketColors = if (light) PocketLight else PocketDark

/** Pocket's look: [light] for the light interface, otherwise the dark one. */
@Composable
fun PocketTheme(light: Boolean, content: @Composable () -> Unit) {
    val c = pocketColors(light)
    val scheme = if (light) {
        lightColorScheme(primary = c.accent, background = c.gallery, surface = c.sheet, onSurface = c.title)
    } else {
        darkColorScheme(primary = c.accent, background = c.gallery, surface = c.sheet, onSurface = c.title)
    }
    MaterialTheme(colorScheme = scheme, typography = PocketTypography) {
        CompositionLocalProvider(LocalPocketColors provides c, content = content)
    }
}

/**
 * Pocket's text styles: Material's with no letter spacing. Its bodyLarge, what Text draws in, puts
 * 0.5 between letters, so the words ran wider than the phone's measured ones ("Flip horizontally"
 * 97.8 for a 90 capsule, "Screen Size" 88.5 for 84); sizes and line heights stay Material's. The
 * titles that need it take [PocketSize.TitleTracking] themselves.
 */
val PocketTypography: Typography = Typography().withoutLetterSpacing()

/** These styles with no letter spacing, all else kept. */
fun Typography.withoutLetterSpacing(): Typography {
    fun TextStyle.plain() = copy(letterSpacing = 0.sp)
    return Typography(
        displayLarge = displayLarge.plain(),
        displayMedium = displayMedium.plain(),
        displaySmall = displaySmall.plain(),
        headlineLarge = headlineLarge.plain(),
        headlineMedium = headlineMedium.plain(),
        headlineSmall = headlineSmall.plain(),
        titleLarge = titleLarge.plain(),
        titleMedium = titleMedium.plain(),
        titleSmall = titleSmall.plain(),
        bodyLarge = bodyLarge.plain(),
        bodyMedium = bodyMedium.plain(),
        bodySmall = bodySmall.plain(),
        labelLarge = labelLarge.plain(),
        labelMedium = labelMedium.plain(),
        labelSmall = labelSmall.plain(),
    )
}

/**
 * The file of the settings Pocket shares with the app's full interface, the full one's own: one
 * store both read, so a switch between the two keeps them (the light interface), each under the
 * full interface's name for it.
 */
const val SHARED_PREFS_FILE = "interface"

/** Pocket's own settings, kept by the system: the light interface (off: dark) and the like. */
class PocketPrefs(context: Context) {
    private val prefs = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
    private val shared = context.getSharedPreferences(SHARED_PREFS_FILE, Context.MODE_PRIVATE)

    /** Shared with the full interface ([SHARED_PREFS_FILE]); what Pocket kept alone before, until set there. */
    var lightInterface: Boolean
        get() = shared.getBoolean(LIGHT_INTERFACE, prefs.getBoolean(LIGHT_INTERFACE, false))
        set(on) = shared.edit().putBoolean(LIGHT_INTERFACE, on).apply()

    var pressureSlider: Boolean
        get() = prefs.getBoolean(PRESSURE_SLIDER, true)
        set(on) = prefs.edit().putBoolean(PRESSURE_SLIDER, on).apply()

    var rightHanded: Boolean
        get() = prefs.getBoolean(RIGHT_HAND, false)
        set(on) = prefs.edit().putBoolean(RIGHT_HAND, on).apply()

    /** Every stroke's own smoothing (Actions › Prefs): stabilisation, motion filtering and its expression, 0..1, none at first. */
    var stabilisation: Float
        get() = prefs.getFloat(STABILISATION, 0f)
        set(v) = prefs.edit().putFloat(STABILISATION, v).apply()

    var motionFiltering: Float
        get() = prefs.getFloat(MOTION, 0f)
        set(v) = prefs.edit().putFloat(MOTION, v).apply()

    var motionExpression: Float
        get() = prefs.getFloat(EXPRESSION, 0f)
        set(v) = prefs.edit().putFloat(EXPRESSION, v).apply()

    /** Motion filtering keeps the stroke's end on the finger; off at first. */
    var tipAttached: Boolean
        get() = prefs.getBoolean(TIP_ATTACHED, false)
        set(on) = prefs.edit().putBoolean(TIP_ATTACHED, on).apply()

    /** Delays & Timers, as set. */
    var delays: PocketDelays
        get() = DelayRow.entries.fold(PocketDelays()) { d, row -> if (prefs.contains(DELAY + row.name)) d.with(row, prefs.getFloat(DELAY + row.name, d[row])) else d }
        set(d) = prefs.edit().apply { for (row in DelayRow.entries) putFloat(DELAY + row.name, d[row]) }.apply()

    /** Brush scaling: relative to the screen, or (as the phone ships) to the canvas. */
    var brushOnScreen: Boolean
        get() = prefs.getBoolean(BRUSH_ON_SCREEN, false)
        set(on) = prefs.edit().putBoolean(BRUSH_ON_SCREEN, on).apply()

    /** Warp's Advanced Mesh: all 16 of the warp's points to drag, not only its corners; off at first. */
    var advancedMesh: Boolean
        get() = prefs.getBoolean(ADVANCED_MESH, false)
        set(on) = prefs.edit().putBoolean(ADVANCED_MESH, on).apply()

    /** Transform's Snapping page: Magnetics and Snapping (off at first), the distance (3) and velocity (Max, 10). */
    var magnetics: Boolean
        get() = prefs.getBoolean(MAGNETICS, false)
        set(on) = prefs.edit().putBoolean(MAGNETICS, on).apply()
    var snapping: Boolean
        get() = prefs.getBoolean(SNAPPING, false)
        set(on) = prefs.edit().putBoolean(SNAPPING, on).apply()
    var snapDistance: Float
        get() = prefs.getFloat(SNAP_DISTANCE, SNAP_DISTANCE_FIRST)
        set(v) = prefs.edit().putFloat(SNAP_DISTANCE, v).apply()
    var snapVelocity: Float
        get() = prefs.getFloat(SNAP_VELOCITY, SNAP_VELOCITY_MOST)
        set(v) = prefs.edit().putFloat(SNAP_VELOCITY, v).apply()

    /** Transform's interpolation by its place (Nearest neighbor, Bilinear, Bicubic): Bilinear at first. */
    var interpolation: Int
        get() = prefs.getInt(INTERPOLATION, 1)
        set(v) = prefs.edit().putInt(INTERPOLATION, v).apply()

    /** Project canvas (Actions › Prefs): the artwork alone on a second display while one is connected; off at first. */
    var projectCanvas: Boolean
        get() = prefs.getBoolean(PROJECT_CANVAS, false)
        set(on) = prefs.edit().putBoolean(PROJECT_CANVAS, on).apply()

    /** Brush cursor (Actions › Prefs): the brush's outline under the finger while it paints; off at first. */
    var brushCursor: Boolean
        get() = prefs.getBoolean(BRUSH_CURSOR, false)
        set(on) = prefs.edit().putBoolean(BRUSH_CURSOR, on).apply()

    /** QuickMenu (Actions › Prefs): a finger's double tap on the canvas opens it; off at first. */
    var quickMenu: Boolean
        get() = prefs.getBoolean(QUICK_MENU, false)
        set(on) = prefs.edit().putBoolean(QUICK_MENU, on).apply()

    /** QuickShape on a stroke held still (QuickMenu's "QuickShape" button turns it off and on); on at first. */
    var quickShapeHold: Boolean
        get() = prefs.getBoolean(QUICK_SHAPE_HOLD, true)
        set(on) = prefs.edit().putBoolean(QUICK_SHAPE_HOLD, on).apply()

    /** QuickMenu's menus as the shared core keeps them (names and buttons); none kept: "QuickMenu 1" as it starts. */
    var quickMenus: String?
        get() = prefs.getString(QUICK_MENUS, null)
        set(v) = prefs.edit().putString(QUICK_MENUS, v).apply()

    /** Which of QuickMenu's menus is in use (its place in the list). */
    var quickMenuActive: Int
        get() = prefs.getInt(QUICK_MENU_ACTIVE, 0)
        set(v) = prefs.edit().putInt(QUICK_MENU_ACTIVE, v).apply()

    private companion object {
        const val FILE = "pocket_interface"
        const val QUICK_MENU = "quick_menu"
        const val QUICK_MENUS = "quick_menus"
        const val QUICK_MENU_ACTIVE = "quick_menu_active"
        const val QUICK_SHAPE_HOLD = "quickshape_hold"
        const val PROJECT_CANVAS = "project_canvas"
        const val BRUSH_CURSOR = "brush_cursor"
        const val LIGHT_INTERFACE = "light_interface"
        const val PRESSURE_SLIDER = "brush_pressure_slider"
        const val RIGHT_HAND = "right_hand_interface"
        const val STABILISATION = "stabilisation"
        const val MOTION = "motion_filtering"
        const val EXPRESSION = "motion_filtering_expression"
        const val TIP_ATTACHED = "tip_attachment"
        const val DELAY = "delay."
        const val BRUSH_ON_SCREEN = "brush_scaling_screen"
        const val ADVANCED_MESH = "advanced_mesh"
        const val MAGNETICS = "transform_magnetics"
        const val SNAPPING = "transform_snapping"
        const val SNAP_DISTANCE = "transform_snap_distance"
        const val SNAP_VELOCITY = "transform_snap_velocity"
        const val INTERPOLATION = "transform_interpolation"
    }
}
