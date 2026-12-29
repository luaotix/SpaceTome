import type { Batch } from './api.ts';

export const resources: { first?: Batch; charts?: Promise<void>; words?: Promise<void> } = {};

function library(path: string): Promise<void> {
  return new Promise(resolve => {
    const script = document.createElement('script');
    script.src = path;
    script.onload = script.onerror = () => resolve();
    document.head.append(script);
  });
}

export function charts() {
  return resources.charts ??= library('/assets/chart.umd.min.js').then(async () => {
    const {initCharts} = await import('../shared/charts.js');
    initCharts();
  }).catch(error => console.warn('图表不可用，保留数据表',error));
}

export function words() {
  return resources.words ??= library('/assets/wordcloud2.js');
}
