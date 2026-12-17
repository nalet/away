// Only the remote canvas receives pointer input. Never send an Away click
// to a toolbar or dialog belonging to the controller.
const basic = new Map();
function row(start, names) {
  for (const [i, name] of names.split(' ').entries()) basic.set(start + i, name);
}
row(1, 'Escape Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus Equal Backspace Tab');
row(16, 'KeyQ KeyW KeyE KeyR KeyT KeyY KeyU KeyI KeyO KeyP BracketLeft BracketRight Enter ControlLeft');
row(30, 'KeyA KeyS KeyD KeyF KeyG KeyH KeyJ KeyK KeyL Semicolon Quote Backquote ShiftLeft Backslash');
row(44, 'KeyZ KeyX KeyC KeyV KeyB KeyN KeyM Comma Period Slash ShiftRight NumpadMultiply AltLeft Space CapsLock');
row(59, 'F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 NumLock ScrollLock');
row(71, 'Numpad7 Numpad8 Numpad9 NumpadSubtract Numpad4 Numpad5 Numpad6 NumpadAdd Numpad1 Numpad2 Numpad3 Numpad0 NumpadDecimal');
row(86, 'IntlBackslash F11 F12');
const extra = new Map([
  [28, 'NumpadEnter'], [29, 'ControlRight'], [53, 'NumpadDivide'], [55, 'PrintScreen'], [56, 'AltRight'],
  [71, 'Home'], [72, 'ArrowUp'], [73, 'PageUp'], [75, 'ArrowLeft'], [77, 'ArrowRight'], [79, 'End'],
  [80, 'ArrowDown'], [81, 'PageDown'], [82, 'Insert'], [83, 'Delete'], [91, 'MetaLeft'], [92, 'MetaRight'], [93, 'ContextMenu']
]);

export async function input(page, events) {
  if (!Array.isArray(events) || events.length > 4096) throw Error('events');
  for (const [kind, a, b, c, d] of events) {
    if (kind === 'key' || kind === 'char') {
      const safe = await page.evaluate(() => {
        const target = document.activeElement;
        const canvas = document.querySelector('canvas#kvm');
        if (!canvas || document.querySelectorAll('#kvm').length !== 1 ||
          document.querySelector('.modal.in,[role=dialog]:not([aria-hidden=true]),[role=alertdialog]:not([aria-hidden=true]),dialog[open]')) return false;
        if (!target || target === document.body || target === canvas || target.matches('canvas#cursor_canvas')) return true;
        // AMI H5Viewer focuses a transparent keyboard input in the display
        // container. It is never a login field or part of a controller form.
        if (!target.matches('input#kvm_textbox') || target.type !== 'text' || target.form ||
          target.hasAttribute('form') || target.readOnly || target.disabled || target.closest('form, [role=dialog], [role=alertdialog]') ||
          document.querySelectorAll('#kvm_textbox').length !== 1 || getComputedStyle(target).opacity !== '0' ||
          !target.parentElement?.matches('div') || !target.parentElement.contains(canvas)) return false;
        const { left, top, width, height } = canvas.getBoundingClientRect();
        if (!width || !height) return false;
        const front = document.elementFromPoint(left + width / 2, top + height / 2);
        return front === canvas || !!front?.matches('canvas#cursor_canvas');
      });
      if (!safe) throw Error('focus');
      if (kind === 'char') {
        if (!b || a < 32 || a > 126) continue;
        const character = String.fromCharCode(a);
        const shifted = '~!@#$%^&*()_+{}|:"<>?';
        const i = shifted.indexOf(character);
        const key = i === -1 ? character.toLowerCase() : '\x601234567890-=[]\\;\',./'[i];
        await page.keyboard.press(character === key ? key : 'Shift+' + key);
      } else {
        const key = (b ? extra : basic).get(a);
        if (key) await page.keyboard[c ? 'down' : 'up'](key);
      }
      continue;
    }
    const [x, y] = kind === 'move' ? [a, b] : [c, d];
    const point = await page.evaluate(([x, y]) => {
      const canvas = document.querySelector('canvas#kvm');
      if (!canvas || x < 0 || y < 0 || x >= canvas.width || y >= canvas.height) return null;
      const bounds = canvas.getBoundingClientRect();
      const left = bounds.left + (x + 0.5) * bounds.width / canvas.width;
      const top = bounds.top + (y + 0.5) * bounds.height / canvas.height;
      if (!document.elementFromPoint(left, top)?.matches('canvas#kvm,canvas#cursor_canvas')) return null;
      return [left, top];
    }, [x, y]);
    if (!point) throw Error('outside');
    await page.mouse.move(...point);
    if (kind === 'wheel') await page.mouse.wheel(b ? a : 0, b ? 0 : -a);
    if (kind === 'button') await page.mouse[b ? 'down' : 'up']({ button: ['left', 'middle', 'right'][a] });
  }
}
