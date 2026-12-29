// Offline resource refresh only. Derived from QcClip src/emoji.rs and
// src/symbols.rs (Apache-2.0), see vendor/qcclip/PICKER.md and its notices.
// Keep the generated catalog in the repo. Normal builds need no generator.
const fs = require("node:fs");
const path = require("node:path");
const { createHash } = require("node:crypto");
const { zstdDecompressSync } = require("node:zlib");
const sharp = require("sharp");

const dir = process.argv[2];
const out = path.resolve(__dirname, "../apps/space-tome/clip/catalog");
const inputs = {
  "emoji/emoji-test.txt": "dd2acc2df1f84bfc6b4ed8f10dd2cdfd3e6b92e8",
  "emoji/annotations-zh.xml": "7df578940e8593c110be00d4ee8333055d3b46a0",
  "emoji/twemoji.json.zst": "dabcdcd80ff8023ee6c623f8a9c66037cf056b63",
  "symbols/UnicodeData.txt": "57f7264a1b8d336cd16273e8c565910a914e9079",
};

function read(file) {
  const b = fs.readFileSync(path.join(dir, file));
  const hash = createHash("sha1").update("blob " + b.length + "\0").update(b).digest("hex");
  if (hash !== inputs[file]) throw Error("Expected pinned Git blob for " + file);
  return b;
}
const lines = file => read(file).toString("utf8").split(/\r?\n/);
const key = glyph => glyph.replaceAll("\ufe0f", "");
const annotations = new Map();
for (const line of lines("emoji/annotations-zh.xml")) {
  const m = line.match(/<annotation cp="([^"]+)"([^>]*)>([^<]*)<\/annotation>/);
  if (!m) continue;
  const cp = key(m[1]);
  const a = annotations.get(cp) || {};
  a[m[2].includes('type="tts"') ? "name" : "words"] = m[3]
    .replaceAll(" | ", " ").replaceAll("&quot;", '"').replaceAll("&apos;", "'")
    .replaceAll("&lt;", "<").replaceAll("&gt;", ">").replaceAll("&amp;", "&");
  annotations.set(cp, a);
}

const groups = [
  "Smileys & Emotion", "People & Body", "Animals & Nature", "Food & Drink",
  "Travel & Places", "Activities", "Objects", "Symbols",
];
const aliases = {
  "😀": "开心 高兴 微笑 哈哈", "😄": "开心 高兴 笑脸", "😂": "笑哭 哭笑不得",
  "😅": "尴尬 汗", "🥹": "感动", "🤔": "疑问 想", "😏": "滑稽", "🐶": "狗头 doge",
  "👍": "赞 点赞 赞同 赞成 好的 棒", "🤝": "握手 合作", "👌": "好的 没问题 ok",
  "❤": "红心 爱心 喜欢", "🫶": "比心 爱心", "🙏": "谢谢 拜托 祈祷",
  "💯": "满分 一百", "🌟": "星星 闪烁", "⭐": "星星 五角星",
  "✅": "勾 对勾 正确 完成", "❌": "叉 错误 取消", "🎉": "庆祝 撒花 祝贺",
  "🫪": "扭曲的脸", "🫯": "打架 搏斗", "🫍": "虎鲸", "🫈": "毛怪 毛茸茸",
  "🧑‍🩰": "芭蕾舞者 芭蕾舞", "🛘": "山体滑坡", "🪊": "长号", "🪎": "宝箱",
};
// Unicode encodes some mixed-tone pairs as longer ZWJ sequences. Keep each
// exact input sequence, but show their variants under the existing base.
const pairs = new Map([
  ["🫱‍🫲", "🤝"], ["👩‍🤝‍👩", "👭"], ["👩‍🤝‍👨", "👫"], ["👨‍🤝‍👨", "👬"],
  ["🧑‍❤‍💋‍🧑", "💏"], ["🧑‍❤‍🧑", "💑"], ["🧑‍🐰‍🧑", "👯"], ["👨‍🐰‍👨", "👯‍♂"],
  ["👩‍🐰‍👩", "👯‍♀"], ["🧑‍🫯‍🧑", "🤼"], ["👨‍🫯‍👨", "🤼‍♂"], ["👩‍🫯‍👩", "🤼‍♀"],
]);
let category = -1;
const emoji = new Map();
const variants = [];
for (const line of lines("emoji/emoji-test.txt")) {
  if (line.startsWith("# group: ")) category = groups.indexOf(line.slice(9));
  if (category < 0) continue;
  const m = line.match(/^([0-9A-F ]+);\s*fully-qualified\s*# \S+ E[\d.]+ (.+)$/);
  if (!m) continue;
  const glyph = String.fromCodePoint(...m[1].trim().split(" ").map(v => parseInt(v, 16)));
  const cp = key(glyph);
  const base = cp.replace(/[\u{1f3fb}-\u{1f3ff}]/gu, "");
  if (base !== cp) {
    variants.push([pairs.get(base) || base, glyph]);
    continue;
  }
  const { name, words } = annotations.get(cp) || {};
  emoji.set(cp, {
    category, name: name || aliases[cp]?.split(" ")[0] || m[2],
    search: [m[2], words, aliases[cp]].filter(Boolean).join(" "), glyphs: [glyph],
  });
}
for (const [base, glyph] of variants) emoji.get(base).glyphs.push(glyph);

// Range selection, filtering and order follow QcClip. Promote familiar
// Chinese typography and add keyboard aliases to the Unicode English names.
const ranges = [
  [[0x3000, 0x303f], [0xff01, 0xff5e]],
  [[0x2190, 0x21ff], [0x27f0, 0x27ff], [0x2900, 0x297f]],
  [[0x2200, 0x22ff], [0x27c0, 0x27ef], [0x2980, 0x29ff]],
  [[0x20a0, 0x20cf]], [[0x25a0, 0x25ff]], [[0x2500, 0x257f]],
  [[0x2600, 0x26ff], [0x2700, 0x27bf]], [[0x2300, 0x23ff]],
  [[0x2100, 0x214f]], [[0x2460, 0x24ff]],
];
const common = [
  "，。！？、；：“”‘’「」『』《》〈〉【】（）〔〕〖〗—…·•～﹏～—–‥‧※§¶"
    + "!\"#$%&'()*+,-./:;<=>?@[\\]^_" + String.fromCharCode(96) + "{|}~",
  "←↑→↓↔↕↖↗↘↙↩↪↵⇐⇑⇒⇓⇔⇕➜➤",
  "±×÷≠≈≤≥≡∞∑∏√∛∫∆∇∂∈∉∅∩∪∀∃∧∨⊕⊥∠∥°′″‰‱π²³¹⁰⁴⁵⁶⁷⁸⁹¼½¾⅓⅔",
  "￥¥$€£¢₩₹₽₿฿₫₱₺", "●○◎◉◌◐◑◒◓◆◇■□▲△▼▽▶▷◀◁",
  "─│┌┐└┘├┤┬┴┼━┃┏┓┗┛┣┫┳┻╋╭╮╰╯",
  "★☆✦✧✩✪♥♡❤❥♠♣♦✓✔✗✘☑☐☒♪♫☀☁☂☃☾☽⚡☎✉✂✈♀♂",
  "⌘⌥⌃⇧⌫⌦⏎⌨⌀⌚⌛", "©®™℃℉№℡℅ΩαβγδεζηθικλμνξοπρστυφχψωΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩ",
  "①②③④⑤⑥⑦⑧⑨⑩⑪⑫⑬⑭⑮⑯⑰⑱⑲⑳⓪❶❷❸❹❺❻❼❽❾❿ⅠⅡⅢⅣⅤⅥⅦⅧⅨⅩⅪⅫⅰⅱⅲⅳⅴⅵⅶⅷⅸⅹⅺⅻ",
];
const names = new Map();
for (const line of lines("symbols/UnicodeData.txt")) {
  const [hex, name, cat] = line.split(";");
  if (name && !name.startsWith("<") && !cat.startsWith("C") && !cat.startsWith("M")) {
    names.set(String.fromCodePoint(parseInt(hex, 16)), name.toLowerCase());
  }
}
const hints = [
  ["，,", "逗号"], ["。.", "句号"], ["、", "顿号"], ["！!", "感叹号 叹号"], ["？?", "问号"],
  ["；;", "分号"], ["：:", "冒号"], ["“”\"", "双引号"], ["‘’'", "单引号"], ["「」", "直角引号 单引号"],
  ["『』", "双直角引号 双引号"], ["《》", "书名号"], ["〈〉", "单书名号 尖括号"],
  ["【】", "方头括号 方括号"], ["（）()", "圆括号 小括号"], ["[]〔〕〖〗", "中括号 方括号"],
  ["{}", "花括号 大括号"], ["—", "破折号 长横线"], ["–-", "短横线 连接号"], ["…", "省略号"],
  ["·", "间隔号 中点"], ["•", "项目符号 圆点"], ["～~", "波浪号"], ["﹏", "波浪线"],
  ["※", "参考标记"], ["§", "章节号"], ["¶", "段落号"], ["←⇐", "左箭头 向左"],
  ["→⇒➜➤", "右箭头 向右"], ["↓⇓", "下箭头 向下"], ["↑⇑", "上箭头 向上"],
  ["↔⇔", "左右箭头 双向"], ["↕⇕", "上下箭头 双向"], ["↵⏎", "回车 换行"],
  ["±", "正负号 加减"], ["×", "乘号 乘法 叉"], ["÷", "除号 除法"], ["≠", "不等于"],
  ["≈", "约等于 近似"], ["≤", "小于等于 不大于"], ["≥", "大于等于 不小于"], ["≡", "恒等于"],
  ["∞", "无穷大 无限"], ["∑", "求和 西格玛"], ["∏", "连乘"], ["√", "平方根 根号 对勾"],
  ["∛", "立方根"], ["∫", "积分"], ["∆Δ", "增量 德尔塔"], ["∂", "偏导数"], ["∈", "属于"],
  ["∉", "不属于"], ["∅", "空集"], ["∩", "交集"], ["∪", "并集"], ["∠", "角度"], ["°", "度 角度"],
  ["′", "分 角分"], ["″", "秒 角秒"], ["‰", "千分号"], ["‱", "万分号"], ["%", "百分号"],
  ["π", "圆周率 派"], ["²", "平方 上标"], ["³", "立方 上标"], ["½", "二分之一 分数"],
  ["￥¥", "人民币 日元 元"], ["$", "美元 美金"], ["€", "欧元"], ["£", "英镑"], ["¢", "美分"],
  ["₩", "韩元"], ["₹", "卢比"], ["₽", "卢布"], ["₿", "比特币"], ["●", "实心圆 圆点"],
  ["○", "空心圆 圆圈"], ["◎", "同心圆"], ["◆◇", "菱形"], ["■□", "方块 方形 正方形"],
  ["▲△▼▽▶▷◀◁", "三角形"], ["★", "实心五角星 星星"], ["☆", "空心五角星 星星"],
  ["✦✧", "四角星 星星"], ["♥♡❤❥", "爱心 心形 红心"], ["✓✔", "对勾 正确 打勾 勾号"],
  ["✗✘", "叉号 错误 打叉"], ["☑", "已勾选 复选框 对勾"], ["☐☒", "复选框 方框"],
  ["♪♫", "音符 音乐"], ["☀", "太阳 晴天"], ["☁", "云 多云"], ["☂", "雨伞 下雨"],
  ["☃", "雪人 下雪"], ["☾☽", "月亮"], ["⚡", "闪电"], ["☎", "电话"], ["✉", "信封 邮件"],
  ["✂", "剪刀"], ["✈", "飞机"], ["♀", "女性 女"], ["♂", "男性 男"], ["⌘", "命令键"],
  ["⌫", "退格键"], ["⌨", "键盘"], ["⌀", "直径"], ["©", "版权"], ["®", "注册商标"],
  ["™", "商标"], ["℃", "摄氏度 温度"], ["℉", "华氏度 温度"], ["№", "编号"],
  ["ΩΩ", "欧姆 电阻 希腊字母"], ["α", "阿尔法 希腊字母"], ["β", "贝塔 希腊字母"],
  ["γ", "伽马 希腊字母"], ["θ", "西塔 希腊字母"], ["μ", "微 米 希腊字母"],
];
const symbols = new Map();
function addSymbol(glyph, category) {
  const name = names.get(glyph);
  if (!name || !glyph.trim() || symbols.has(glyph)) return;
  const words = hints.find(([set]) => set.includes(glyph))?.[1];
  const extra = name.includes("circled") ? "带圈 圆圈 序号" : name.includes("roman numeral") ? "罗马数字" :
    name.includes("greek") ? "希腊字母" : name.includes("arrow") ? "箭头" : "";
  symbols.set(glyph, {
    category, name: words?.split(" ")[0] || name, glyphs: [glyph],
    search: [name, words, extra].filter(Boolean).join(" "),
  });
}
for (const [cat, list] of common.entries()) for (const cp of list) addSymbol(cp, cat);
for (const [cat, blocks] of ranges.entries()) {
  for (const [a, b] of blocks) {
    for (let i = a; i <= b; i++) {
      const cp = String.fromCodePoint(i);
      if (!/[Ａ-Ｚａ-ｚ０-９]/u.test(cp)) addSymbol(cp, cat);
    }
  }
}

const svgs = JSON.parse(zstdDecompressSync(read("emoji/twemoji.json.zst")));
const images = [];
const glyphOrder = [];
function encode(items, withImages) {
  return [...items.values()].sort((a,b) => a.category - b.category)
    .map(({ category, name, search, glyphs }) => {
      if (withImages) glyphOrder.push(...glyphs);
      return [category, name, search, ...glyphs].join("\t") + "\n";
    }).join("");
}
const faces = encode(emoji, true);
const chars = encode(symbols, false);
if (new Set(glyphOrder.map(key)).size !== Object.keys(svgs).length) throw Error("Missing glyph");
async function tile(cp) {
  const svg = svgs[key(cp)];
  if (!svg || !svg.startsWith("<svg") || /href\s*=|<image|<!DOCTYPE|<script/i.test(svg))
    throw Error("Expected local paths in glyph " + cp);
  return sharp(Buffer.from(svg), { density: 96 }).resize(48, 48)
    .webp({ lossless: true, effort: 6 }).toBuffer();
}

async function generate() {
  for (let i = 0; i < glyphOrder.length; i += 16) {
    images.push(...await Promise.all(glyphOrder.slice(i, i + 16).map(tile)));
  }
  // Absolute little-endian offsets, including one past the last image.
  // A single tile can be decoded without loading or decompressing its neighbours.
  const index = Buffer.alloc((images.length + 1) * 4);
  let offset = index.length;
  index.writeUInt32LE(offset, 0);
  for (const [i, tile] of images.entries()) {
    offset += tile.length;
    index.writeUInt32LE(offset, (i + 1) * 4);
  }
  fs.mkdirSync(out, { recursive: true });
  fs.writeFileSync(path.join(out, "emoji.tsv"), faces);
  fs.writeFileSync(path.join(out, "symbols.tsv"), chars);
  fs.writeFileSync(path.join(out, "glyphs.bin"), Buffer.concat([index, ...images]));
  console.log({ emoji: emoji.size, symbols: symbols.size, glyphs: images.length, bytes: offset });
}

generate().catch(e => { console.error(e); process.exitCode = 1; });
