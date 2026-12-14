import androidx.compose.runtime.Composable
@Composable fun Copy(size: TextUnit) { Text("Body", fontSize = size) }
Copy(size = 9.sp) // expect: android-tiny-text
@Composable fun Target(size: Dp) { Box(Modifier.size(size).clickable {}) }
Target(size = 26.dp) // expect: android-small-touch-target
@Composable fun FixedCopy() { Text("Body", fontSize = 9.sp) } // expect: android-tiny-text
FixedCopy()
Copy(size = computed)
Target(size = 48.dp)
Text("Body", fontSize = 14.sp)
Box(Modifier.size(48.dp).clickable {})
@Composable fun ExpressionCopy(size: TextUnit) = Text("Body", fontSize = size)
ExpressionCopy(size = 9.sp) // expect: android-tiny-text
@Composable fun ExpressionTarget(side: Dp) = Box(Modifier.size(side).clickable {})
ExpressionTarget(side = 26.dp) // expect: android-small-touch-target
@Composable fun ExpressionBranch(size: TextUnit) = Text("Body", fontSize = size)
ExpressionBranch(size = if (compact) 9.sp else 14.sp) // expect: android-tiny-text
ExpressionCopy(size = 14.sp)
ExpressionCopy(size = computed)
ExpressionTarget(side = 48.dp)
ExpressionTarget(side = computed)
@Composable fun RowScope.ScopedCopy(size: TextUnit) = Text("Body", fontSize = size)
Row { ScopedCopy(size = 9.sp) } // expect: android-tiny-text
@Composable fun ShadowedCopy(size: TextUnit) { var size = computed; Text("Body", fontSize = size) }
ShadowedCopy(size = 9.sp)
