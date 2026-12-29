import { build, finite, shift } from '../../overview/overview-model.js';
import { scoreForDisplay } from '../../score/activity-score-model.js';
import { layouts } from '../../keyboard/keyboard-heatmap-view.js';
import { allocatePositions, isUnreportedPosition, primaryKeyCounts, positionInfo } from '../../keyboard/key-positions.js';
import { hourlyActivity, hourLabel } from '../../shared/hourly-activity.js';

export const stations = Object.freeze({
  home: { title: '穹顶浑天仪', hint: '拖动外环，看地板上的金色主星转过刻度。', control: '外环角度', section: 'home-overview' },
  keyboard: { title: '寻星镜', hint: '沿星板移动目镜，查看每个实体键位的次数。', control: '目镜位置', section: 'keyboard-heatmap' },
  space: { title: '双轮赤道仪', hint: '拨动左右手轮，沿齿轮看指针落向刻度。', control: '选择手轮', section: 'space-actions' },
  text: { title: '分光台', hint: '转动调焦筒，或点选墙上的光带查看时段。', control: '调焦时刻', section: 'text-rhythm' },
  writing: { title: '星图绘制桌', hint: '横向拖动图纸，循着笔迹翻看七日写作。', control: '图纸位置', section: 'writing-history' },
});

const printed = new Intl.NumberFormat('zh-CN', { maximumFractionDigits: 2 });
export const figure = value => finite(value) ? printed.format(value) : '—';
export const hourText = hourLabel;
export function observation(page, snapshot, date, layoutId) {
  const info = snapshot ? build(snapshot.sources.space, snapshot, date) : null;
  const rhythm = page === 'text' ? hourlyActivity(info?.textDay, info?.keyDay, info?.today, info?.text, info?.keyboard) : null;
  const hours = rhythm?.chars?.values || Array(24).fill(null), peak = rhythm?.chars?.peaks[0] ?? -1;
  const layout = layouts[layoutId];
  const raw = info?.heatmap;
  const sourceKeys = raw ? primaryKeyCounts(raw) : null;
  const counts = sourceKeys && allocatePositions(sourceKeys, layoutId);
  const keys = page === 'keyboard' ? layout.keys.map(key => {
    const desc = positionInfo(key.id, sourceKeys, layoutId);
    const unreported = Boolean(counts && isUnreportedPosition(key.id, counts));
    return { id: key.id, name: key.physical || desc.name || key.label,
      x: (key.x + key.width / 2) / layout.bounds.width,
      y: (key.y + key.height / 2) / layout.bounds.height,
      value: counts && !unreported ? counts[key.id] || 0 : null, unreported, estimated: Boolean(counts && desc.estimated) };
  }) : [];
  const writing = new Map((info?.writingDays || []).map(day => [day.date, day]));
  const week = Array.from({ length: 7 }, (_, i) => {
    const day = shift(date, i - 6), record = writing.get(day);
    return { date: day, value: finite(record?.words) ? record.words : null, source: record?.wordSource };
  });
  const sourceName = { home: 'keystats', keyboard: 'keystats', space: 'space', text: 'windinput', writing: 'writing' }[page];
  const pending = !snapshot || Boolean(snapshot.liveSources && !snapshot.sources[sourceName]);
  return { page, date, layoutId, keys, hours, peak, rhythm, week,
    sides: [info?.spaceDay?.leftCombo, info?.spaceDay?.rightCombo].map(v => finite(v) ? v : null),
    score: page === 'home' && snapshot ? scoreForDisplay(snapshot, date).score : null,
    pending };
}

export function reading(data, index) {
  const waiting = data.pending ? '正在等候统计' : '暂无当日记录';
  switch (data.page) {
    case 'home': return ['综合评分', figure(data.score), finite(data.score) ? '分' : waiting];
    case 'keyboard': {
      const key = data.keys[index];
      const note = key.unreported ? '硬件功能键 · 来源未独立上报'
        : !finite(key.value) ? waiting : key.estimated ? '次 · 含历史估算' : '次实体按键';
      return [key.name, figure(key.value), note];
    }
    case 'space': return [index ? '右空格组合' : '左空格组合', figure(data.sides[index]),
      finite(data.sides[index]) ? '次触发' : waiting];
    case 'text': {
      const keys = data.rhythm?.keys?.values[index], clicks = data.rhythm?.clicks?.values[index];
      const unit = finite(data.hours[index]) ? '字符' : '暂无字符记录';
      const note = finite(keys) ? `${unit} · 键击 ${figure(keys)} 次 · 点击 ${figure(clicks)} 次`
        : data.peak >= 0 ? unit + ' · 高峰 ' + hourText(data.peak) : finite(data.hours[index]) ? unit : waiting;
      return [hourText(index) + ' — ' + hourText(index + 1), figure(data.hours[index]), note];
    }
    case 'writing': {
      const day = data.week[index];
      return [day.date.slice(5, 7).replace(/^0/, '') + '月' + Number(day.date.slice(8)) + '日写作', figure(day.value),
        day.source === 'weekly-peak' ? '字 · 周报峰值' : day.source === 'daily' ? '字 · 每日记录' : data.pending ? waiting : '当日缺少记录'];
    }
  }
}
