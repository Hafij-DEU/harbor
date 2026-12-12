package com.hafij.harborfiles

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
fun WhatsNewDialog(state: AppState) {
    val releases = listOf(
        state.appVersion to "Swipe left or right to move between Recent, Browse and Connect, on phones and tablets. Harbor Files no longer installs APKs, so Google Play Protect stops blocking it.",
        "0.1.26" to "What’s new opens after updating and can be found in Settings → About.",
        "0.1.25" to "Harbor asks whether to keep transferring or cancel and close while a copy or move is in progress.",
        "0.1.24" to "Access MeshDrop device files from Harbor and connect to them more reliably.",
    )
    fun close() {
        state.prefs.whatsNewSeen = state.appVersion
        state.showWhatsNew = false
    }
    AlertDialog(
        onDismissRequest = ::close,
        title = { Text("What’s new in Harbor Files") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                for ((version, note) in releases) {
                    Column {
                        Text(version, style = MaterialTheme.typography.titleSmall)
                        Text(note)
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = ::close) { Text("Done") } },
    )
}
