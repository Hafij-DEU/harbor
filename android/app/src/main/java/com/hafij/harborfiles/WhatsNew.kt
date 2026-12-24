package com.hafij.harborfiles

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** One release; [changes] are pairs of kind (New, Improved, Fixed, Removed) and text. */
data class Release(val version: String, val date: String, val changes: List<Pair<String, String>>)

/** Reads assets/CHANGELOG.md: "## 0.1.29 (2026-12-24)" and below it "- New: text". Newest first. */
fun parseChangelog(text: String): List<Release> {
    val out = ArrayList<Release>()
    for (line in text.lines()) {
        Regex("""## (\S+) \((\d{4}-\d{2}-\d{2})\)""").matchEntire(line.trim())?.let { out += Release(it.groupValues[1], it.groupValues[2], emptyList()) }
        Regex("""- (New|Improved|Fixed|Removed): (.+)""").matchEntire(line.trim())?.let { m ->
            if (out.isNotEmpty()) out[out.size - 1] = out.last().let { it.copy(changes = it.changes + (m.groupValues[1] to m.groupValues[2])) }
        }
    }
    return out
}

@Composable
fun WhatsNewDialog(state: AppState) {
    val releases = remember {
        parseChangelog(state.ctx.assets.open("CHANGELOG.md").bufferedReader().use { it.readText() }).take(4)
    }
    val fresh = System.currentTimeMillis() < state.newBadgeExpiresAt
    fun close() {
        state.prefs.whatsNewSeen = state.appVersion
        state.showWhatsNew = false
    }
    AlertDialog(
        onDismissRequest = ::close,
        title = { Text("What’s new in Reefora Files") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                releases.forEachIndexed { i, r -> ReleaseCard(r, latest = i == 0, tag = i == 0 && fresh) }
            }
        },
        confirmButton = { TextButton(onClick = ::close) { Text("Done") } },
    )
}

@Composable
private fun ReleaseCard(r: Release, latest: Boolean, tag: Boolean) {
    var open by remember { mutableStateOf(latest) }
    Surface(shape = RoundedCornerShape(16.dp), color = MaterialTheme.colorScheme.surface) {
        Column(Modifier.fillMaxWidth().clickable { open = !open }.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(r.version, Modifier.weight(1f), style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
                Text(r.date, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (open) for ((kind, text) in r.changes) Column {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(kind, color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.Bold)
                    if (tag) NewTag()
                }
                Text(text, style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}

@Composable
fun NewTag() = Text("NEW", Modifier.background(Color(0xFFE01B24), RoundedCornerShape(6.dp)).padding(horizontal = 6.dp, vertical = 1.dp),
    color = Color.White, fontSize = 10.sp, fontWeight = FontWeight.Bold)
