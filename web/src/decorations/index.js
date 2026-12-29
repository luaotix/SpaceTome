/* Optional visual ornaments loader; core statistics never depend on this directory. */
import { initMechanicalHand } from './mechanical-hand.js';
import { initDawnEffects } from './dawn-effects.js';
import { initForestTypewriter } from './forest-typewriter.js';
import { initSteampunkTheme } from './steampunk-theme.js';

for (const init of [
  initMechanicalHand,
  initDawnEffects,
  initForestTypewriter,
  initSteampunkTheme,
]) {
  try {
    init();
  } catch (error) {
    console.warn('装饰模块初始化已跳过：', error);
  }
}
