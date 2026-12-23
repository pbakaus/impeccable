// persona-options.json as a module, for the extension: once Chrome stops a background worker that imports JSON, the
// worker can't start again. The CLI reads the JSON; tests/extension-walks.test.mjs fails when the two differ.
export default {
  devices: ['desktop', 'tablet', 'mobile'],
  sees: ['normal', 'older-eyes', 'colour-blind'],
  disabilities: ['low-vision', 'blind', 'colour-blind', 'motor', 'hearing', 'cognitive', 'dyslexia'],
  aliases: { phone: 'mobile', older: 'older-eyes' },
};
