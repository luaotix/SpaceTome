/* Shared numeric and unit formatting helpers. */
export const finite = (value) => typeof value === 'number' && Number.isFinite(value) && value >= 0;

// Use one explicit grouping policy for counts and measured values. Keep
// identifiers, timestamps, editable strings and datasets outside this path.
const formats = new Map();
function decimal(value, digits, fixed) {
  if (!Number.isFinite(value)) return '—';
  const key = digits * 2 + Number(fixed);
  if (!formats.has(key)) {
    formats.set(key, new Intl.NumberFormat('zh-CN', {
      useGrouping: true, maximumFractionDigits: digits, minimumFractionDigits: fixed ? digits : 0
    }));
  }
  return formats.get(key).format(value);
}

export function number(value, digits = 0) {
  return decimal(value, digits, false);
}

export function signed(value, digits = 0) {
  return value > 0 ? '+' + number(value, digits) : number(value, digits);
}

export function percent(value, digits = 1) {
  return typeof value === 'number' && Number.isFinite(value) ? number(value * 100, digits) + '%' : '—';
}

export function shareFraction(fraction) {
  if (!Number.isFinite(fraction)) return '—';
  if (fraction > 0 && fraction < 0.001) return '<0.1%';
  return number(fraction * 100, 1) + '%';
}

export function shareText(value, total) {
  if (value && total > 0 && (value * 100) / total < 0.1) return '<0.1%';
  return `${number(total ? (value * 100) / total : 0, 1)}%`;
}

export function duration(minutesValue) {
  if (minutesValue === null || !Number.isFinite(minutesValue)) return '—';
  if (minutesValue < 1 && minutesValue > 0) return number(minutesValue * 60, 1) + ' 秒';
  if (minutesValue < 60) return number(minutesValue, 2) + ' 分钟';
  const hours = number(Math.floor(minutesValue / 60)) + ' 小时';
  const remainder = minutesValue % 60;
  return hours + (remainder >= 0.005 ? ' ' + number(remainder, 2) + ' 分钟' : '');
}

export function byteSize(bytes) {
  return Number.isFinite(bytes)
    ? (bytes >= 1048576 ? decimal(bytes / 1048576, 2, true) + ' MB' : decimal(bytes / 1024, 1, true) + ' KB')
    : '—';
}
