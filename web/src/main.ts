import './core/compat.js';
import { begin } from './core/api.ts';
import { resources, charts, words } from './core/resources.ts';

// Start fresh source checks independently of optional charts or scene imports.
resources.first = begin(false);
void charts();
void words();

void import('./themes/exhibit-loader.ts').catch(error => {
  delete document.documentElement.dataset.exhibitPending;
  console.warn('展览未能载入，保留统计明细', error);
});
void import('./app.js').catch(error => {
  const notice = document.querySelector<HTMLElement>('#source-refresh-error');
  if (notice) {
    notice.hidden = false;
    notice.textContent = '工作台暂时无法启动，请刷新后重试。';
  }
  console.error(error);
});
