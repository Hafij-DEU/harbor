package com.hafij.harborfiles

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Smartphone
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Nearby devices. With [paths], a tap on a device sends them. */
@Composable
fun FerryScreen(state: AppState, paths: List<String>) {
    var forget by remember { mutableStateOf<FerryPeer?>(null) }
    var byAddress by remember { mutableStateOf(false) }
    LaunchedEffect(Ferry.on) { if (Ferry.on) Ferry.refresh() }
    Column(Modifier.fillMaxSize().statusBarsPadding().verticalScroll(rememberScrollState()).padding(bottom = 110.dp).readable()) {
        TopBar(if (paths.isEmpty()) "Ferry" else "Send ${paths.size} with Ferry", { state.pop() }) {
            if (Ferry.on) IconButton(onClick = { Ferry.refresh() }) { Icon(Icons.Rounded.Refresh, "Look again") }
        }
        Card {
            SwitchRow("Ferry", "Sends files straight to devices in this network, encrypted", Ferry.on) { yes ->
                state.prefs.ferryOn = yes
                if (yes) FerryService.start(state.ctx) else FerryService.stop(state.ctx)
            }
            if (Ferry.on) SwitchRow("Everyone can send, for 10 minutes", "Off: paired devices only", Ferry.everyone) { Ferry.letEveryone(it) }
            SwitchRow("Take files from paired devices without asking", "Saved in Download/Ferry", state.prefs.ferryAuto) {
                state.prefs.ferryAuto = it
                if (Ferry.on) state.toast("Used the next time Ferry is turned on")
            }
        }
        if (Ferry.moves.isNotEmpty()) Card {
            for (m in Ferry.moves.values.sortedBy { it.transfer }) MoveRow(m)
        }
        if (Ferry.on) {
            Text("Devices", Modifier.padding(start = 22.dp, top = 14.dp), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
            Card {
                if (Ferry.peers.isEmpty()) Text(
                    if (Ferry.trouble.isEmpty()) "No device yet. On the other device open Ferry in Reefora Files and let everyone send. Both must be in the same Wi-Fi."
                    else "Devices can't be found by themselves: ${Ferry.trouble}",
                    Modifier.padding(16.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Ferry.peers.forEachIndexed { i, p ->
                    if (i > 0) Divider()
                    val sending = paths.isNotEmpty() && p.here
                    Row(Modifier.fillMaxWidth().clickable(enabled = sending) { if (Ferry.send(p, paths)) state.pop() }
                        .padding(horizontal = 16.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(if (p.os == "android" || p.os == "ios") Icons.Rounded.Smartphone else Icons.Rounded.Computer, null, tint = MaterialTheme.colorScheme.primary)
                        Spacer(Modifier.width(18.dp))
                        Column(Modifier.weight(1f)) {
                            Text(p.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(if (!p.here) "Paired · not in this network now" else if (p.trusted) "Paired" else "Not paired",
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        if (p.trusted) TextButton(onClick = { forget = p }) { Text("Forget") }
                        else TextButton(onClick = { Ferry.pair(p) }) { Text("Pair") }
                        if (sending) TextButton(onClick = { if (Ferry.send(p, paths)) state.pop() }) { Text("Send", fontWeight = FontWeight.Bold) }
                    }
                }
            }
            if (paths.isEmpty()) Text("To send: select files, tap Send, then Nearby device (Ferry).", Modifier.padding(horizontal = 22.dp, vertical = 8.dp),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            else TextButton(onClick = { byAddress = true }, Modifier.padding(horizontal = 14.dp)) { Text("Send to an address…") }
            ServerService.wifiIp(state.ctx)?.let {
                Text("This phone's address: $it", Modifier.padding(horizontal = 22.dp, vertical = 4.dp), style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
    forget?.let { p ->
        ConfirmDialog("Forget ${p.name}?", "Its files are asked about again until you pair anew.", "Forget", { forget = null }) { Ferry.forget(p); forget = null }
    }
    if (byAddress) AddressDialog({ byAddress = false }) { a -> byAddress = false; if (Ferry.sendTo(a, paths)) state.pop() }
}

@Composable
private fun AddressDialog(close: () -> Unit, ok: (String) -> Unit) {
    var v by remember { mutableStateOf("") }
    val a = ferryAddress(v)
    AlertDialog(
        onDismissRequest = close,
        title = { Text("Send to an address") },
        text = {
            Column {
                Text("The other device shows its address on its Ferry page.")
                OutlinedTextField(v, { v = it }, Modifier.padding(top = 10.dp).fillMaxWidth(), singleLine = true, placeholder = { Text("192.168.1.5") })
            }
        },
        confirmButton = { TextButton(enabled = a != null, onClick = { a?.let(ok) }) { Text("Send") } },
        dismissButton = { TextButton(onClick = close) { Text("Cancel") } },
    )
}

@Composable
private fun MoveRow(m: FerryMove) {
    Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(if (m.receiving) "Receiving from ${m.who}" else "Sending to ${m.who}", maxLines = 1, overflow = TextOverflow.Ellipsis)
            Spacer(Modifier.height(6.dp))
            if (m.total > 0) LinearProgressIndicator({ (m.done.toFloat() / m.total).coerceIn(0f, 1f) }, Modifier.fillMaxWidth())
            else LinearProgressIndicator(Modifier.fillMaxWidth())
            Spacer(Modifier.height(4.dp))
            Text(if (m.total > 0) "${fmtSize(m.done)} of ${fmtSize(m.total)}" else "Waiting for the other device…",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        IconButton(onClick = { Ferry.cancel(m.transfer) }) { Icon(Icons.Rounded.Close, "Cancel") }
    }
}

/** Questions that must be seen on every screen: an offer, or a pairing code. */
@Composable
fun FerryQuestions(state: AppState) {
    LaunchedEffect(Ferry.message) { Ferry.message?.let { Ferry.message = null; state.toast(it) } }
    LaunchedEffect(Ferry.arrived) { if (Ferry.arrived > 0) state.rev++ }
    val c = Ferry.code
    val o = Ferry.offers.firstOrNull()
    if (c != null) AlertDialog(
        onDismissRequest = {},
        title = { Text("Pair with ${Ferry.nameOf(c.first)}?") },
        text = {
            Column {
                Text("Both devices must show this same code. If the codes differ, tap “They differ”.")
                Text(c.second.chunked(3).joinToString(" "), Modifier.fillMaxWidth().padding(top = 14.dp), fontSize = 32.sp, fontWeight = FontWeight.Bold,
                    fontFamily = FontFamily.Monospace, textAlign = TextAlign.Center)
            }
        },
        confirmButton = { TextButton(onClick = { Ferry.confirm(true) }) { Text("Same code") } },
        dismissButton = { TextButton(onClick = { Ferry.confirm(false) }) { Text("They differ") } },
    )
    else if (o != null) AlertDialog(
        onDismissRequest = {},
        title = { Text("${o.from} wants to send you files") },
        text = {
            Column {
                o.names.take(4).forEach { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                if (o.names.size > 4) Text("… and ${o.names.size - 4} more")
                Text("${o.files} ${if (o.files == 1) "file" else "files"}, ${fmtSize(o.bytes)}", Modifier.padding(top = 8.dp), fontWeight = FontWeight.SemiBold)
                Text(if (o.trusted) "A paired device. Saved in Download/Ferry." else "This device is not paired. Accept only if you expect these files.",
                    Modifier.padding(top = 8.dp), color = if (o.trusted) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error)
            }
        },
        confirmButton = { TextButton(onClick = { Ferry.answer(o, true) }) { Text("Accept") } },
        dismissButton = { TextButton(onClick = { Ferry.answer(o, false) }) { Text("Decline") } },
    )
}
