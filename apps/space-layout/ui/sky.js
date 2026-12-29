"use strict";
// A deterministic panorama. Terrain, curtains, and stars share one seed.
function panorama(day) {
    const c = document.querySelector('#sky'), ctx = c.getContext('2d');
    const w = c.width = 1800, h = c.height = 700;
    let seed = 351;
    function rnd() { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed / 4294967296; }
    const clamp = (x) => Math.max(0, Math.min(1, x));
    const stops = day ? ['#4a7491', '#91b9bd', '#d2d8bb', '#e8cfa6'] : ['#16253e', '#254366', '#486888', '#9287a4'];
    const grad = ctx.createLinearGradient(0, 0, 0, 490);
    stops.forEach((s, i) => grad.addColorStop(i / 3, s));
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, w, h);
    function shine(x, y, r, color) { let g = ctx.createRadialGradient(x, y, 0, x, y, r); g.addColorStop(0, color); g.addColorStop(1, '#00000000'); ctx.fillStyle = g; ctx.fillRect(x - r, y - r, r * 2, r * 2); }
    if (day) {
        shine(1430, 306, 240, '#fff1b68c');
        ctx.fillStyle = '#ffe8b4';
        ctx.beginPath();
        ctx.arc(1430, 306, 46, 0, 7);
        ctx.fill();
    }
    else {
        ctx.globalCompositeOperation = 'screen';
        for (let n = 0; n < 3; n++) {
            for (let i = 0; i < w; i++) {
                let t = i / w, y = 205 + 73 * Math.sin(t * 10 + .34 + n * .83) + 20 * Math.cos(t * 18 + n * .86) + n * 43 - 19 * Math.sin(t * 25 + n * .3);
                let a = (.54 + .28 * Math.sin(t * 16 + n * 2) + .05 * Math.cos(t * 70) + .06 * Math.sin(i * .23) + rnd() * .12) * [.54, .31, .18][n];
                let g = ctx.createLinearGradient(0, y - 235, 0, y + 67);
                const color = t < .55 ? '93,211,188' : '155,157,227';
                g.addColorStop(0, 'rgba(' + color + ',0)');
                g.addColorStop(.57, 'rgba(' + color + ',' + a * .28 + ')');
                g.addColorStop(.77, 'rgba(' + color + ',' + a * .81 + ')');
                g.addColorStop(.85, 'rgba(' + color + ',' + a * .4 + ')');
                g.addColorStop(1, 'rgba(' + color + ',0)');
                ctx.fillStyle = g;
                ctx.fillRect(i, 0, 1, h);
            }
        }
        for (let i = 0; i < 530; i++) {
            let x = w * rnd(), y = rnd() * 353, r = .24 + 1.58 * rnd() ** 4;
            ctx.globalAlpha = (.24 + rnd() * .66) * (1 - y / 490);
            ctx.fillStyle = '#e1f9ff';
            ctx.beginPath();
            ctx.arc(x, y, r, 0, 7);
            ctx.fill();
            if (r > 1.56)
                shine(x, y, 7, '#a7cafb6f');
        }
        ctx.globalAlpha = 1;
        ctx.globalCompositeOperation = 'source-over';
    }
    const waterline = 557;
    function mountain(anchors, base, face, snow, amount) {
        let points = new Array(w);
        function segment(x1, y1, x2, y2, amp) {
            if (x2 - x1 <= 1) {
                points[x1] = y1;
                return;
            }
            let x = (x1 + x2) >> 1, y = (y1 + y2) / 2 + (rnd() - .5) * amp;
            segment(x1, y1, x, y, amp * .62);
            segment(x, y, x2, y2, amp * .62);
        }
        for (let i = 0; i < anchors.length - 1; i++)
            segment(Math.round(i * w / (anchors.length - 1)), anchors[i], Math.round((i + 1) * w / (anchors.length - 1)), anchors[i + 1], amount);
        ctx.fillStyle = base;
        ctx.beginPath();
        ctx.moveTo(0, waterline);
        points.forEach((y, x) => ctx.lineTo(x, y));
        ctx.lineTo(w, waterline);
        ctx.fill();
        const image = ctx.getImageData(0, 0, w, waterline), p = image.data;
        function rgb(hex) { return [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16)); }
        const rock = rgb(base), light = rgb(face), ice = rgb(snow);
        for (let x = 0; x < w; x++) {
            const at = (x) => points[Math.min(w - 1, Math.max(0, x | 0))];
            for (let y = Math.ceil(points[x]); y < waterline; y++) {
                const d = y - points[x], z = x + .44 * d + 12 * Math.sin(x * .014) * Math.sin(.018 * d) + 2 * Math.cos(y * .18 + x * .12);
                const slope = (at(z + 17) - at(z - 17)) * .021 + (at(z + 4) - at(z - 4)) * .034;
                const lit = clamp(.4 + slope);
                const edge = (at(z + 3) - at(z - 3)) * .05 + .13 * Math.sin(z * .52) + .09 * Math.cos(.19 * y + .14 * x) + .12 * rnd();
                const cap = clamp((waterline - y) / 190) * (amount > 30 ? 1 : .38);
                const snowline = clamp((cap * cap * (.38 + .52 * lit) + edge) * 1.5 - d / 86) * clamp(1 - d / 148);
                let alpha = clamp(1 - d / 230), noise = (rnd() - .5) * 7;
                for (let m = 0; m < 3; m++) {
                    let a = rock[m] + (light[m] - rock[m]) * lit * alpha;
                    p[(y * w + x) * 4 + m] = a + (ice[m] - a) * snowline + noise;
                }
            }
        }
        ctx.putImageData(image, 0, 0);
    }
    mountain([335, 268, 340, 297, 382, 339, 378, 347, 423, 422, 432, 430, 405, 341, 395, 297, 351, 302, 227, 312, 265], day ? '#788e9e' : '#455d7e', day ? '#99adb3' : '#6890a4', '#d9edf6', 37);
    mountain([371, 326, 244, 309, 387, 334, 392, 441, 467, 461, 480, 432, 390, 425, 345, 282, 360, 319, 365], day ? '#4f6b80' : '#263e5e', day ? '#73919a' : '#456788', '#c1dbe7', 50);
    mountain([372, 403, 416, 474, 465, 496, 479, 509, 523, 509, 498, 522, 501, 487, 460, 443, 429, 372, 347], day ? '#37566a' : '#1b304b', day ? '#587985' : '#364f70', '#829fae', 24);
    let lake = ctx.getImageData(0, 0, w, h), px = lake.data;
    for (let y = waterline; y < h; y++) {
        let d = y - waterline, k = (rnd() - .5) * d * .22, v = rnd() * 9;
        for (let x = 0; x < w; x++) {
            let pos = (y * w + x) * 4, xx = Math.max(0, Math.min(w - 1, (x + k + 4 * Math.cos(x * .012 + y)) | 0)), src = (Math.max(0, Math.floor(waterline - 1 - d * 1.67 + v * .2 * d / 32)) * w + xx) * 4;
            for (let j = 0; j < 3; j++)
                px[pos + j] = px[src + j] * (.71 - d * .0015) + [11, 20, 26][j] + v;
        }
    }
    ctx.putImageData(lake, 0, 0);
    for (let side of [0, 1]) {
        ctx.save();
        if (side) {
            ctx.translate(w, 0);
            ctx.scale(-1, 1);
        }
        ctx.fillStyle = day ? '#294359' : '#14263d';
        for (let x = 0; x < 390; x++) {
            let y = 510 + 100 * x / 390 + Math.sin(x / 53) * 16 + Math.cos(x / 11) * 2 + (side ? Math.sin(x / 124) * 22 + 11 : 0);
            ctx.fillRect(x, y, 1, Math.max(0, 615 - y - x / 14));
            if (x % 3 == 0) {
                let a = (.22 + rnd() ** 2) * Math.max(0, 1 - x / 350) * 95;
                ctx.beginPath();
                ctx.moveTo(x, y - a);
                for (let s of [1, -1]) {
                    for (let i = 1; i < 7; i++) {
                        ctx.lineTo(x + a * i * .019 * s, y - a + a * i / 6);
                        ctx.lineTo(x + a * i * .008 * s, y - a + a * i / 6 - .04 * a);
                    }
                    ctx.lineTo(x, y + 3);
                    ctx.lineTo(x, y - a);
                }
                ctx.fill();
            }
        }
        ctx.restore();
    }
    let vignette = ctx.createLinearGradient(0, 0, 0, h);
    vignette.addColorStop(0, '#10213654');
    vignette.addColorStop(.35, '#12213808');
    vignette.addColorStop(.76, '#13213816');
    vignette.addColorStop(1, '#0e1b32b8');
    ctx.fillStyle = vignette;
    ctx.fillRect(0, 0, w, h);
}
