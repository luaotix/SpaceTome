// Shared Chart.js lifecycle. Views supply their own data, tooltip wording,
// scales and interaction hooks; the canvas owns exactly one live instance.
interface ChartOptions {
  type: string;
  data: { labels: unknown[]; datasets: unknown[] };
  options: Record<string, unknown>;
  plugins?: unknown[];
}
interface ChartHandle {
  config: ChartOptions;
  data: ChartOptions['data'];
  options: ChartOptions['options'];
  resize(): void;
  update(mode: 'none'): void;
  destroy(): void;
}
interface ChartLibrary {
  new (canvas: HTMLCanvasElement, options: ChartOptions): ChartHandle;
  getChart(canvas: HTMLCanvasElement): ChartHandle | undefined;
}

export function renderChart(canvas: HTMLCanvasElement, config: ChartOptions): ChartHandle {
  const {Chart} = globalThis as typeof globalThis & {Chart: ChartLibrary};
  const existing = Chart.getChart(canvas);
  if (existing?.config.type === config.type) {
    existing.data = config.data;
    existing.options = config.options;
    existing.resize();
    existing.update('none');
    return existing;
  }
  existing?.destroy();
  return new Chart(canvas, config);
}
