import androidx.compose.runtime.Composable
Row { Text("Primary", modifier = Modifier.weight(1f).background(primary).clickable { proceed() }) } // expect: android-clickable-text-not-button
Text("Primary", modifier = Modifier.fillMaxWidth().background(primary).clickable { proceed() }) // expect: android-clickable-text-not-button
Text("Primary", modifier = Modifier.background(primary).combinedClickable(onClick = { proceed() })) // expect: android-clickable-text-not-button
Text("Primary", modifier = Modifier.background(theme.primary).clickable { proceed() }) // expect: android-clickable-text-not-button
LazyColumn { items(entries) { Text(it, modifier = Modifier.background(primary).clickable {}) } }
LazyRow { itemsIndexed(entries) { _, item -> Text(item, modifier = Modifier.weight(1f).background(primary).clickable {}) } }
ListItem(headlineContent = { Text("Entry", modifier = Modifier.background(primary).clickable {}) })
NavigationDrawerItem(label = { Text("Entry", modifier = Modifier.background(primary).clickable {}) })
DropdownMenuItem(text = { Text("Entry", modifier = Modifier.background(primary).clickable {}) })
Text("Primary", modifier = Modifier.background(primary).clickable(role = Role.Button) {})
