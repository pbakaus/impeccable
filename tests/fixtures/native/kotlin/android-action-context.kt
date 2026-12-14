import androidx.compose.runtime.Composable
AlertDialog(confirmButton = { Text("Confirm", modifier = Modifier.clickable {}) }) // expect: android-clickable-text-not-button
AlertDialog(dismissButton = { Text("Cancel", modifier = Modifier.clickable {}) }) // expect: android-clickable-text-not-button
Text("Details", modifier = Modifier.clickable { expanded = !expanded }) // expect: android-clickable-text-not-button
Text("Read", textDecoration = TextDecoration.Underline, modifier = Modifier.clickable { open() }) // expect: android-clickable-text-not-button
Row(Modifier.clickable {}) { Text("Entry") }
LazyColumn { items(entries) { Text(it, modifier = Modifier.clickable {}) } }
LazyVerticalGrid(columns = cells) { items(entries) { Text(it, modifier = Modifier.clickable {}) } }
Text("Entry", modifier = Modifier.fillMaxWidth().clickable {})
NavigationDrawerItem(label = { Text("Entry", modifier = Modifier.clickable {}) })
Text("Unknown", modifier = Modifier.clickable {})
Text("Details", modifier = Modifier.fillMaxWidth().clickable { expanded = !expanded }) // expect: android-clickable-text-not-button
