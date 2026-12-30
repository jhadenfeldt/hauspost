package dev.hadenfeldt.hauspost.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PageSize
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import dev.hadenfeldt.hauspost.Brightness
import dev.hadenfeldt.hauspost.Look
import dev.hadenfeldt.hauspost.R
import dev.hadenfeldt.hauspost.Theme
import kotlinx.coroutines.launch

internal val Theme.title
    get() = when (this) {
        Theme.MaterialYou -> R.string.theme_material_you
        Theme.Graphite -> R.string.theme_graphite
        Theme.Paper -> R.string.theme_paper
        Theme.Fjord -> R.string.theme_fjord
        Theme.Moss -> R.string.theme_moss
        Theme.Plum -> R.string.theme_plum
        Theme.Postgelb -> R.string.theme_postgelb
        Theme.HighContrast -> R.string.theme_high_contrast
    }

private val Theme.about
    get() = when (this) {
        Theme.MaterialYou -> R.string.theme_material_you_text
        Theme.Graphite -> R.string.theme_graphite_text
        Theme.Paper -> R.string.theme_paper_text
        Theme.Fjord -> R.string.theme_fjord_text
        Theme.Moss -> R.string.theme_moss_text
        Theme.Plum -> R.string.theme_plum_text
        Theme.Postgelb -> R.string.theme_postgelb_text
        Theme.HighContrast -> R.string.theme_high_contrast_text
    }

/** Swiping to a theme puts it to use at once, on this page too. */
@Composable
fun AppearanceScreen(look: Look, onBack: () -> Unit, onLook: (Look) -> Unit) = Column(Modifier.fillMaxSize().systemBarsPadding()) {
    val palette = LocalPalette.current
    val themes = remember { Theme.here }
    val pager = rememberPagerState(themes.indexOf(look.theme).coerceAtLeast(0)) { themes.size }
    val scope = rememberCoroutineScope()
    val now by rememberUpdatedState(look)
    LaunchedEffect(pager) {
        snapshotFlow { pager.currentPage }.collect { if (themes[it] != now.theme) onLook(now.copy(theme = themes[it])) }
    }
    TopBar(R.string.appearance, onBack)
    Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        BoxWithConstraints(Modifier.padding(top = 8.dp)) {
            val card = min(maxWidth * .58f, 260.dp)
            HorizontalPager(
                pager, Modifier.fillMaxWidth().selectableGroup(), PaddingValues(horizontal = (maxWidth - card) / 2), PageSize.Fixed(card),
                beyondViewportPageCount = 1, pageSpacing = 14.dp,
            ) { page ->
                val theme = themes[page]
                val on = page == pager.currentPage
                val name = stringResource(theme.title)
                HauspostTheme(look.copy(theme = theme)) {
                    val its = LocalPalette.current
                    Box(
                        Modifier.fillMaxWidth().aspectRatio(9f / 14.5f).clip(RoundedCornerShape(18.dp)).background(its.background)
                            .border(2.dp, if (on) its.accent else its.line, RoundedCornerShape(18.dp))
                            .selectable(on, role = Role.RadioButton) { scope.launch { pager.animateScrollToPage(page) } }
                            .semantics { contentDescription = name },
                    ) { SmallInbox() }
                }
            }
        }
        val theme = themes[pager.currentPage]
        Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 14.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }, horizontalAlignment = Alignment.CenterHorizontally) {
            Text(stringResource(theme.title), fontSize = 18.sp, fontWeight = Strong)
            Text(stringResource(theme.about), color = palette.faint, textAlign = TextAlign.Center)
        }
        Row(Modifier.padding(bottom = 18.dp).clearAndSetSemantics {}, Arrangement.spacedBy(7.dp)) {
            repeat(themes.size) { Box(Modifier.size(if (it == pager.currentPage) 18.dp else 7.dp, 7.dp).background(if (it == pager.currentPage) palette.accent else palette.line, CircleShape)) }
        }
        Column(Modifier.widthIn(max = 520.dp).padding(horizontal = Edge), Arrangement.spacedBy(8.dp)) {
            val all = listOf(Brightness.System to R.string.brightness_system, Brightness.Light to R.string.brightness_light, Brightness.Dark to R.string.brightness_dark)
            Choices(all.indexOfFirst { it.first == look.brightness }, all.size, role = Role.RadioButton, onChoose = { onLook(look.copy(brightness = all[it].first)) }) { i, on -> ChoiceText(stringResource(all[i].second), on) }
            SwitchRow(stringResource(R.string.black), stringResource(R.string.black_text), look.black) { onLook(look.copy(black = it)) }
        }
    }
}

/** What an inbox looks like, drawn at the size of a phone and made to fit. */
@Composable
private fun SmallInbox() = BoxWithConstraints(Modifier.fillMaxSize().clearAndSetSemantics {}) {
    val palette = LocalPalette.current
    val small = Density(LocalDensity.current.density * (maxWidth / 330.dp), 1f)
    CompositionLocalProvider(LocalDensity provides small) {
        Column(Modifier.fillMaxSize()) {
            Row(Modifier.padding(start = Edge, end = Edge, top = 16.dp, bottom = 10.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                Glyph(Icons.Menu, null)
                Text(stringResource(R.string.inbox), Modifier.weight(1f), fontSize = 24.sp, fontWeight = Strong)
                Glyph(Icons.Search, null)
            }
            Row(Modifier.padding(horizontal = Rim).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(palette.well).padding(3.dp)) {
                for ((on, title) in listOf(true to R.string.priority, false to R.string.other)) Box(
                    Modifier.weight(1f).height(36.dp).clip(RoundedCornerShape(11.dp)).background(if (on) palette.thumb else palette.well), Alignment.Center,
                ) { ChoiceText(stringResource(title), on) }
            }
            Column(Modifier.padding(top = 8.dp, bottom = 6.dp).sheet().padding(vertical = 5.dp)) {
                New(0, "Nora Lindqvist", "Cabin keys for the weekend", "The spare set is in the blue tin", "9:42")
                New(1, "Tomás Rey", "Revised floor plan", "I moved the door as you asked", "8:55")
                New(0, "Dad", "Photos from the allotment", "The beans are up already", "7:30")
            }
            Seen(0, "Harbour Library", "Two holds are ready", "6:10")
            Seen(2, "Lars Behn", "Access for the new van", "5:48")
            Seen(1, "Per Dahl", "Lunch on Friday?", "")
        }
        Box(Modifier.align(Alignment.BottomEnd).padding(16.dp).size(60.dp).background(palette.accent, RoundedCornerShape(SheetCorner)), Alignment.Center) {
            Glyph(Icons.Pen, null, tint = palette.onAccent)
        }
    }
}

@Composable
private fun New(account: Int, sender: String, subject: String, text: String, time: String) = Row(Modifier.padding(horizontal = Edge - Rim, vertical = 8.dp), Arrangement.spacedBy(12.dp)) {
    val palette = LocalPalette.current
    AccountBar(palette.account(account), Modifier.padding(top = 3.dp).height(56.dp))
    Column {
        Row {
            Text(sender, Modifier.weight(1f), fontSize = 16.sp, fontWeight = Strongest, maxLines = 1)
            Text(time, color = palette.faint, fontSize = 13.sp)
        }
        Text(subject, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(text, color = palette.faint, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun Seen(account: Int, sender: String, subject: String, time: String) =
    Row(Modifier.padding(horizontal = Edge, vertical = 9.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        val palette = LocalPalette.current
        AccountBar(palette.account(account), Modifier.height(12.dp))
        Text(sender, color = palette.soft, fontWeight = Firm, maxLines = 1)
        Text(subject, Modifier.weight(1f), palette.faint, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(time, color = palette.faint, fontSize = 13.sp)
    }
