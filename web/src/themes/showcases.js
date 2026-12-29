const galleryTitles = Object.freeze({
  home: '中央水庭', keyboard: '键盘厅', space: '快捷厅', text: '文字厅', writing: '写作厅',
});

export function showcases(heatmap) {
  return [
  Object.freeze({
    id: 'steampunk',
    label: '铜雾航纪',
    tagline: '珐琅 · 彩窗 · 暴风夜观星台',
    exhibit: './steampunk/observatory.js',
    exhibitHost: 'observatory',
    scheme: 'dark',
    faviconSymbol: 'favicon-steampunk',
    stylesheet: '/assets/themes/steampunk/theme.css',
    heatmap: heatmap([27, 35, 30], [29, 46, 46], [48, 83, 78], [80, 129, 108], [173, 158, 88], [222, 178, 100], [255, 225, 159]),
  }),
  Object.freeze({
    id: 'tide',
    label: '潮汐美术馆',
    tagline: '白石 · 彩鲸 · 海上回廊',
    exhibit: './tide/museum.js',
    exhibitHost: 'tide',
    exhibitTitles: galleryTitles,
    scheme: 'light',
    faviconSymbol: 'favicon-tide',
    stylesheet: '/assets/themes/tide/theme.css',
    heatmap: heatmap([17, 50, 66], [250, 249, 243], [211, 236, 231], [130, 201, 196], [48, 145, 159], [26, 101, 133], [17, 59, 87]),
  }),
  ];
}
