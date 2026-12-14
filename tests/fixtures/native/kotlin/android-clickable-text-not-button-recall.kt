import androidx.compose.runtime.Composable
AlertDialog(confirmButton = { Text("Save", modifier = Modifier.clickable { save() }) }) // expect: android-clickable-text-not-button
AlertDialog(confirmButton = { Text("Save", modifier = Modifier.combinedClickable(onClick = { save() })) }) // expect: android-clickable-text-not-button
AlertDialog(confirmButton = { Text("Action", modifier = Modifier.clickable {}) }) // expect: android-clickable-text-not-button
AlertDialog(confirmButton = { Text("Action", modifier = Modifier.clickable {}) }) // expect: android-clickable-text-not-button
Text("Save", modifier = Modifier.clickable(role = Role.Button) { save() })
Row(modifier = Modifier.clickable(role = Role.Tab) {}) { Text("Tab") }
Text("Save", modifier = Modifier.clickable {}.semantics { role = Role.Button })
TextButton(onClick = {}) { Text("Save") }
Row(modifier = Modifier.clickable {}) { Icon(icon, contentDescription = "Save"); Text("Save") }
AlertDialog(confirmButton = { Text("Save", Modifier.clickable {}) }) // expect: android-clickable-text-not-button
AlertDialog(confirmButton = { Text("Save", Modifier.combinedClickable(onClick = {})) }) // expect: android-clickable-text-not-button
AlertDialog(confirmButton = { Text("Action", modifier = Modifier.clickable {}) }) // expect: android-clickable-text-not-button
AlertDialog(confirmButton = { Text("Action", modifier = Modifier.clickable {}) }) // expect: android-clickable-text-not-button
Box(Modifier.clickable(role = Role.Button) {}) { Text("Save") }
