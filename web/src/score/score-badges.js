/* Small foil-stamped bookplates. Each rank has its own drawing and die-cut silhouette. */
const glint = (x, y, r) => `<path transform="translate(${x} ${y}) scale(${r})" d="M0-4Q.6-.7 3.6 0Q.6.6 0 4Q-.6.7-3.6 0Q-.6-.6 0-4Z"/>`;

function lilySpray() {
  const bells = [[88, 82, -26, 1], [94, 70, -21, .93], [105, 58, -14, .87], [117, 50, -8, .8], [130, 46, 4, .69], [141, 47, 14, .53]];
  const flowers = bells.map(([x, y, angle, size], index) => `<g transform="translate(${x} ${y}) rotate(${angle}) scale(${size})"><g class="fs-lily-bell" style="--fs-unfold-delay:${index * 46}ms">
      <path d="M0-1C-2 4-6 4-7 9L-10 13Q-7 15-4 13Q-2 17 1 14Q4 17 6 13Q9 15 10 12C5 9 8 4 2 1Z" fill="url(#fs-ivory)" stroke="#9e8e5e" stroke-width=".85"/>
      <path d="M-6 12Q-2 10-1 7M3 6L5 11" fill="none" stroke="#aaab88" stroke-width=".7"/>
      <g class="fs-etched" display="none"><path d="M-4 11Q-3 5 0 2M1 4Q4 7 3 12" stroke="#fffce9" fill="none"/>
        <path d="M-5 12L-3 15M4 12L3 15" stroke="#d9af57" stroke-width="1.4"/></g>
      <circle class="fs-pollen" r="1.5" cy="14" fill="#d0a956"/></g></g>`).join('');
  return `<g stroke-linecap="round" stroke-linejoin="round">
      <path d="M99 138C68 125 57 100 55 66C75 77 94 100 99 138Z" fill="#71917b" stroke="#bcbd89"/>
      <path d="M101 138C112 100 137 79 164 70C165 100 132 128 101 138Z" fill="#aec0a1" stroke="#dfcca2"/>
      <path d="M102 138C112 105 124 77 122 57C104 75 96 112 102 138Z" fill="#527a67" stroke="#aebe90" stroke-width=".8"/>
      <g fill="none" stroke-width=".8"><path d="M57 70C65 92 79 116 99 137M62 84L76 100M65 94L83 112M76 93L83 112M80 118L90 125" stroke="#d2d1a5"/>
      <path d="M159 74C141 91 118 118 102 137M148 87L132 96M151 93L128 104M137 107L119 116M129 93L128 103M118 105L116 121" stroke="#648a76"/>
      <path d="M121 62Q114 93 104 123" stroke="#9faf85"/></g>
      <g fill="none" stroke="#e1cb8f"><path d="M101 140C107 113 114 79 131 55C142 39 150 43 145 52" stroke-width="1.7"/>
      <path d="M111 106Q99 73 88 82M115 92Q103 62 94 70M120 78Q114 53 105 58M124 67Q125 46 117 50M132 55Q136 43 130 46M138 48L141 47" stroke-width="1.2"/></g>
      <g class="fs-etched" display="none" fill="none" stroke="#f7e2b3" stroke-width=".75">
        <path d="M57 72Q68 82 91 123M69 94Q76 107 85 116M112 99L106 131M114 124Q147 101 160 78"/>
      </g>${flowers}</g>`;
}

function irisFlower(x, y, angle, scale) {
  return `<g transform="translate(${x} ${y}) rotate(${angle}) scale(${scale})"><g class="fs-iris-petals" stroke-linecap="round" stroke-linejoin="round">
      <path d="M0 3C-5-7-12-19-10-26C-7-32-3-31 0-26C1-34 6-35 8-30C12-22 6-8 2 1" fill="#afb8c3" stroke="#e3d9bc"/>
      <g class="fs-petal-left"><path d="M-2 3C-8-5-13-5-20-12C-29-18-26-22-22-22C-17-24-8-19-4-9Z" fill="#859fbc" stroke="#d5d5c8"/>
      <path d="M0 2C-7-2-17-3-23 1C-31 7-31 16-25 19Q-23 23-19 20C-16 21-13 19-11 15C-7 13-5 6 0 4Z" fill="#8494b2" stroke="#d2cfbb"/>
      <path d="M-20 17Q-16 6-6 4M-24 15Q-18 4-9 3" fill="none" stroke="#5d7286" stroke-width=".8"/></g>
      <g class="fs-petal-right"><path d="M2 2C7-11 17-22 22-19C26-18 23-12 21-9C17-5 9 0 3 6" fill="#b1c0d0" stroke="#e5ded1"/>
      <path d="M3 2C10-2 17-3 22-1C27-1 33 8 30 13C29 17 25 18 23 16C20 18 18 15 17 14C11 12 10 6 2 5Z" fill="#a5b5c7" stroke="#dcddce"/>
      <path d="M25 13Q19 4 9 3M23 9L13 4" fill="none" stroke="#5d7286" stroke-width=".8"/></g>
      <path d="M1 4C-5 7-7 13-5 19C-6 24 0 28 4 25C8 27 13 20 10 15C9 11 5 7 3 4Z" fill="#c2c7ce" stroke="#eee1c6"/>
      <g fill="none" stroke="#5d7286" stroke-width=".8"><path d="M2 23Q-1 15 1 9M6 22Q8 15 4 10M-5-24Q-5-12 0-5M4-26Q4-17 2-8"/></g>
      <path d="M0 4Q-9 6-14 12M3 5Q14 5 18 11M2 5L3 16" fill="none" stroke="#ebbd63" stroke-width="2"/>
      <g class="fs-etched" display="none" fill="none" stroke-width=".85">
        <path d="M-23-17Q-13-16-5-6M-22 10Q-14 2-5 2M24 10Q17 3 8 2M3 12L4 22" stroke="#f8e3b6"/>
        <path d="M0 3L-4-3M2 3L6-5M4 4L10 0" stroke="#f8cc67" stroke-width="1.6"/>
      </g><path class="fs-pollen" d="M-1 4L2-1L5 3L3 7Z" fill="#f9df8b"/></g></g>`;
}

function irisPair() {
  return `<g stroke-linecap="round" stroke-linejoin="round"><g fill="none" stroke="#ccb270" stroke-width="1.7"><path d="M112 140C108 120 95 85 88 69M112 137C116 115 126 96 137 86"/></g>
      <path d="M111 139Q83 122 67 92Q88 103 111 139ZM110 139Q129 116 155 105Q140 123 110 139Z" fill="#87a299" stroke="#c3c2a4" stroke-width=".75"/>
      <path d="M109 139Q91 131 76 120Q91 121 109 139ZM111 139Q116 115 113 99Q106 116 111 139Z" fill="#54776d" stroke="#859d82" stroke-width=".65"/>
      <path d="M72 98L108 136M150 110L116 133" stroke="#d8c68c" stroke-width=".6"/>
      ${irisFlower(89, 67, -13, .91)}${irisFlower(135, 88, 20, .7)}</g>`;
}

function whiteMagnolia() {
  const flowers = `<g stroke-linejoin="round" stroke-linecap="round" stroke-width=".95">
      <path d="M1 4C-15-10-18-34-10-51C-3-49 10-24 6-3Z" fill="#cfceaf" stroke="#e4e0bf"/>
      <path d="M-2 6C-7-7-6-38 6-57C13-45 19-19 7 2Z" fill="#f2e7c9" stroke="#b9b89e"/>
      <g class="fs-petal-left">
        <path d="M0 4C-18 2-42-15-47-34C-22-36-4-16 2 4Z" fill="#f6ecd6" stroke="#d2c6a4"/>
        <path d="M-39-29Q-18-24-3 1M-32-25Q-13-19-3-3" fill="none" stroke="#c3c0a2" stroke-width=".8"/>
      </g>
      <g class="fs-petal-right">
        <path d="M1 4C9-15 25-37 48-41C44-24 29-5 3 6Z" fill="#dce3cf" stroke="#b9c7b3"/>
        <path d="M42-35Q21-20 6 2M33-27L14-9" fill="none" stroke="#afbeaa" stroke-width=".8"/>
      </g>
      <g class="fs-petal-heart">
        <path d="M0 6C-16-6-18-28-16-46C-4-41 7-19 6 2Z" fill="#fff9e8" stroke="#c4c6a5"/>
        <path d="M-1 8C0-14 14-36 30-50C34-25 17-1 1 8Z" fill="#f6f4e2" stroke="#acb69d"/>
        <path d="M-12-37Q-9-16 1 0M26-42Q14-18 5 0" fill="none" stroke="#d2d3b7" stroke-width="1"/>
      </g>
      <path d="M-3 4Q-9 4-13-2Q-13 9 0 12Q13 9 17 0Q9 3 4 2Z" fill="#81926e" stroke="#afbe8d"/>
      <g class="fs-pollen" fill="#d1ab67"><circle cx="-1" cy="2" r="1.15"/><circle cx="2" cy="2.5" r="1.1"/><circle cx="4.5" cy=".7" r="1"/></g></g>`;
  return `<g stroke-linecap="round" stroke-linejoin="round">
      <path d="M72 134Q89 125 102 113Q117 102 122 84M98 116Q88 107 83 92M110 104Q133 106 146 95" fill="none" stroke="#ae9c75" stroke-width="3"/>
      <path d="M74 133Q98 121 113 102M98 115Q88 106 84 97" fill="none" stroke="#e3c99a" stroke-width=".8"/>
      <path d="M81 96Q68 92 67 71Q83 76 86 89L84 97Z" fill="#afbaa4" stroke="#d8cba6" stroke-width=".8"/>
      <path d="M82 92Q81 82 72 75M86 92Q90 85 90 81" fill="none" stroke="#727f68" stroke-width=".7"/>
      <path d="M132 105Q145 113 162 104Q151 98 140 100Q153 95 155 85Q138 88 132 105Z" fill="#91aa8b" stroke="#b3c1a0" stroke-width=".8"/>
      <path d="M137 103L152 91M140 104L155 105" stroke="#526e5e" stroke-width=".6"/>
      <g class="fs-etched" display="none" fill="none" stroke="#eadcb6" stroke-width=".7">
        <path d="M70 77Q75 90 83 94M143 98L145 92M138 102L149 104M90 114L92 108M102 109L101 104"/>
        <path d="M88 124Q99 124 107 118Q95 116 88 124Z" fill="#afc1a4"/>
      </g>
      <g transform="translate(120 88) rotate(9)">${flowers}
        <g class="fs-etched" display="none" fill="none" stroke="#d0b47a" stroke-width=".7">
          <path d="M-10-30Q-2-14 0-3M21-33Q11-17 8-5M-3 3L-6-4M1 2L0-7M4 3L7-4"/>
          <path d="M-7-4H-5M-1-7H1M6-4H8" stroke="#e4b458" stroke-width="2"/>
        </g>
      </g></g>`;
}

function peony() {
  // Petals are drawn in profile in their actual positions. The stamens sit inside
  // the cup, between its back petals and the low, turned-over front lip.
  const washes = [
    ['jade', '#9db9a0', '#397764', '#123e34'],
    ['ink', '#5b9380', '#1a5144', '#092f29'],
    ['silk', '#c2cbb4', '#659680', '#245647'],
    ['shadow', '#457d6d', '#19483d', '#0a3028'],
    ['leaf', '#b8c3a1', '#6f9679', '#37664e']
  ].map(([id, light, mid, dark]) => `<linearGradient id="fs-peony-${id}" x1=".25" y1="0" x2=".6" y2="1" gradientUnits="objectBoundingBox"><stop stop-color="${light}"/><stop offset=".4" stop-color="${mid}"/><stop offset="1" stop-color="${dark}"/></linearGradient>`).join('');
  const petal = (wash, outline, fold, delay) => `<g class="fs-peony-petal" style="--fs-unfold-delay:${delay}ms"><path d="${outline}" fill="url(#fs-peony-${wash})"/><path d="${fold}" fill="none" stroke="#c6d7bd" stroke-width=".6" opacity=".66"/></g>`;
  const stamens = [[127, 55, 1.6], [130, 53, 1.6], [133, 53, 1.5], [133, 49, 1.8], [137, 50, 1.7], [139, 47, 1.45], [142, 50, 1.5], [143, 46, 1.35], [147, 47, 1.5], [146, 51, 1.7], [151, 48, 1.3], [150, 53, 1.4], [144, 55, 1.5], [140, 55, 1.25]];
  return `<g stroke-linecap="round" stroke-linejoin="round">
      <defs>${washes}</defs>
      <g fill="none">
        <path d="M57 140C72 129 86 119 99 108C108 101 113 91 119 81" stroke="#687b5c" stroke-width="2.8"/>
        <path d="M58 139Q82 123 99 108Q109 99 114 88" stroke="#a9b28d" stroke-width=".85"/>
        <path d="M88 117C79 116 70 110 63 103M96 111Q112 116 126 119M80 123Q68 124 60 122" stroke="#789375" stroke-width="1.2"/>
      </g>
      <g fill="url(#fs-peony-leaf)">
        <path d="M81 113C71 113 63 108 58 100L62 101Q56 95 54 87Q62 90 67 94L66 90Q79 99 81 113Z"/>
        <path d="M82 114C78 105 76 98 79 88L82 91L85 79Q90 88 88 95L91 92Q91 105 82 114Z"/>
        <path d="M81 116Q67 112 54 118L58 119L48 123Q58 126 65 123L63 126Q76 124 81 116Z"/>
        <path d="M114 116Q127 110 142 112L138 114Q150 113 157 115Q148 122 140 122L144 124Q127 129 114 116Z"/>
        <path d="M110 115Q122 123 126 133L121 130L125 137Q113 133 107 121Z"/>
      </g>
      <path d="M59 94Q69 103 80 112M84 88Q83 101 82 111M53 122L75 117M119 117Q134 119 150 116M110 120L121 132" fill="none" stroke="#deceb0" stroke-width=".6"/>
      <path class="fs-etched" display="none" d="M81 111L78 101M83 105L87 98M69 104L67 100M73 107L66 106M135 118L144 115M132 118L138 121M60 120L66 121M73 119L69 122" fill="none" stroke="#edf0cb" stroke-width=".7"/>
      <g transform="translate(4 9) scale(.945) rotate(-7 123 67)">
        <path d="M105 88C99 79 98 66 103 57Q110 53 117 59Q123 56 128 59Q137 53 145 55Q148 66 140 78C132 88 119 97 110 94Z" fill="url(#fs-peony-shadow)"/>
        ${petal('ink', 'M119 82C110 85 94 82 86 73C75 65 71 55 63 51Q60 48 65 48C71 48 74 50 78 49C80 46 82 47 85 48C96 53 100 65 109 66Z', 'M66 50C78 53 86 63 94 68M81 50Q90 54 96 62', 18)}
        ${petal('jade', 'M119 74C105 74 88 65 82 55Q78 48 72 43C68 37 75 37 79 39Q79 34 86 38Q89 35 93 39C98 45 101 48 105 50C110 53 114 64 119 74Z', 'M76 40Q85 43 89 49M89 41C99 51 101 60 111 65', 32)}
        ${petal('ink', 'M119 72C110 69 105 57 101 51C97 44 90 37 91 31Q92 27 98 31Q98 26 103 28C105 31 108 32 111 31C118 31 117 41 121 44C125 48 126 59 123 65Z', 'M95 31Q102 36 104 44M107 34Q116 39 117 50', 46)}
        ${petal('jade', 'M118 64C119 53 116 49 114 42Q110 36 112 31Q114 26 119 28Q120 23 124 25Q128 29 131 25Q137 22 137 28C136 34 133 36 134 39C135 47 130 57 124 63Z', 'M115 30C120 29 126 36 124 43M132 29Q128 35 129 39', 57)}
        ${petal('silk', 'M122 64C129 54 127 45 133 38Q138 33 139 29Q141 24 144 27Q146 31 150 27Q156 23 156 29C154 34 153 35 154 37C156 42 149 48 145 53L137 62Z', 'M139 36Q145 31 151 31M148 38Q140 46 136 53', 72)}
        ${petal('jade', 'M131 69C143 62 148 46 157 42Q160 39 163 36Q165 33 167 37Q171 35 171 39Q172 42 169 45Q175 44 173 49C167 56 167 62 159 66L150 73Z', 'M157 48Q162 42 167 41M151 61Q157 51 165 50', 83)}
        ${petal('silk', 'M133 78C150 74 157 61 166 58C170 56 172 53 175 52Q178 51 177 55Q182 53 180 57Q178 61 179 64C179 72 169 77 160 79L143 82Z', 'M154 75Q167 69 174 59M162 75Q173 72 177 66', 90)}
        ${petal('shadow', 'M98 74C97 65 89 57 88 52Q84 45 89 46Q94 45 98 50Q100 46 103 50C108 56 107 60 112 61Q120 64 123 73L116 82Z', 'M90 48Q97 55 102 60', 104)}
        ${petal('silk', 'M111 72C110 64 101 57 101 52Q95 45 99 44Q102 43 105 46Q108 42 112 47Q117 49 118 54Q123 56 124 63L122 72Z', 'M99 45Q103 46 108 52M112 49L117 57', 119)}
        ${petal('jade', 'M119 68C117 62 113 56 113 50Q113 45 117 47Q118 42 121 46Q123 48 126 45Q130 42 130 47Q128 54 129 59L125 70Z', 'M117 49Q122 52 121 57M127 48L126 54', 126)}
        <path d="M121 71Q126 62 133 58Q140 54 148 54Q145 62 136 69L127 74Z" fill="#4e7052"/>
        <g class="fs-pollen">${stamens.map(([x, y, n], i) => `<path d="M${121 + i % 5} ${72 + i % 3} Q${x - 8} ${y + 2} ${x} ${y}" fill="none" stroke="${i % 2 ? '#d7ac58' : '#e5c778'}" stroke-width=".82"/><ellipse cx="${x}" cy="${y}" rx="${n}" ry=".92" transform="rotate(-34 ${x} ${y})" fill="${i % 3 ? '#e2bd63' : '#f0d485'}"/>`).join('')}</g>
        ${petal('shadow', 'M119 91C108 94 90 90 79 80Q73 74 66 73Q61 70 64 67Q67 64 72 66C70 62 70 60 73 60Q78 62 84 63C92 62 99 72 108 74L124 83Z', 'M65 68Q74 68 81 75M76 64Q83 67 91 75M84 80Q92 85 101 86', 147)}
        ${petal('ink', 'M124 92C108 94 98 79 95 73C93 68 87 65 88 60Q89 57 94 60Q95 55 100 57Q104 58 108 63C115 64 115 73 121 76L132 82Z', 'M91 60Q96 62 101 69M103 61Q110 68 113 75', 162)}
        ${petal('jade', 'M120 89C114 80 110 74 107 70Q100 64 104 62Q108 59 114 64Q115 58 120 58Q124 58 126 64Q132 65 132 69Q137 72 134 79Z', 'M106 63Q115 68 118 74M118 61Q123 64 125 69', 174)}
        ${petal('ink', 'M115 96C120 84 129 79 135 73C141 66 151 63 155 60Q159 55 163 57Q168 58 165 62Q172 60 171 64C167 70 168 73 164 78Q159 88 148 91Q131 97 115 96Z', 'M121 92Q133 85 144 75Q150 70 157 67M147 84Q156 77 164 73M148 71Q152 66 159 63', 187)}
        <g class="fs-peony-petal" style="--fs-unfold-delay:212ms">
          <path d="M116 93C119 84 128 81 132 75C136 69 139 68 143 68C146 68 146 65 150 65C156 65 157 68 154 70C150 74 152 74 150 78C147 83 142 87 136 90C130 94 123 95 116 93Z" fill="url(#fs-peony-ink)"/>
          <path d="M130 80C134 76 136 68 142 68Q146 69 149 66C152 64 157 65 156 68Q154 72 150 73Q151 70 148 70Q142 73 139 75Q134 79 130 80Z" fill="url(#fs-peony-silk)"/>
          <path d="M124 91Q135 85 141 78M137 74Q143 69 147 70M149 67Q152 66 154 67" fill="none" stroke="#c7d5bb" stroke-width=".7" opacity=".75"/>
        </g>
        <g class="fs-peony-petal" style="--fs-unfold-delay:222ms">
          <path d="M87 81C90 80 92 83 95 80C100 75 103 76 107 78C109 79 110 75 114 76C119 75 121 79 121 82Q128 85 132 87C135 90 129 96 122 97C111 100 104 95 99 92C93 89 87 85 87 81Z" fill="url(#fs-peony-shadow)"/>
          <path d="M88 81Q93 84 96 79C99 75 102 76 105 77Q109 80 111 77C115 74 120 77 121 82Q117 78 114 80C110 83 108 83 104 81Q100 78 97 82C94 85 91 85 88 81Z" fill="url(#fs-peony-silk)"/>
          <path d="M96 85Q103 87 108 91M105 84Q108 85 114 91M119 83Q124 88 127 88" fill="none" stroke="#b5cbb0" stroke-width=".7" opacity=".68"/>
        </g>
        ${petal('shadow', 'M85 78C86 88 97 92 104 94Q100 94 97 91Q104 101 115 100Q129 99 140 94Q145 91 146 89C140 90 137 91 133 90Q122 88 117 90Q108 89 102 85Q99 82 96 83Q91 82 85 78Z', 'M92 84Q104 93 113 94M119 95Q130 97 138 92', 231)}
        <path d="M103 99Q112 104 117 104Q127 99 132 92Q125 94 121 96L126 90Q120 90 114 95Q108 99 103 99Z" fill="#416950"/>
        <path d="M108 101Q118 100 124 95" fill="none" stroke="#93a282" stroke-width=".75"/>
      </g></g>`;
}

const plates = {
  S: { name: '铃兰', die: 'M112 10C152 10 179 40 179 80V147Q179 177 151 193L112 211L73 193Q45 177 45 147V80C45 40 72 10 112 10Z', paper: ['#53745e', '#284f40'], rim: '#bfaa75', ink: '#f3e9cc', draw: lilySpray },
  SS: { name: '双鸢尾', die: 'M111 8L163 25L185 57L178 143L163 178L112 210L60 178L46 143L39 57L61 25Z', paper: ['#506e73', '#2b484d'], rim: '#c4ad7b', ink: '#f0e2bd', draw: irisPair },
  SSS: { name: '白玉兰', die: 'M112 6Q130 23 154 25Q160 45 183 48V141Q181 180 150 193L112 211L74 193Q43 180 41 141V48Q64 45 70 25Q94 23 112 6Z', paper: ['#375a56', '#1f3d38'], rim: '#d6be8b', ink: '#eee7c8', draw: whiteMagnolia },
  SSSS: { name: '墨绿牡丹', die: 'M112 6Q128 5 137 18Q156 12 164 28Q183 31 181 51Q197 61 188 81Q196 97 183 110L183 146Q181 177 153 193L112 213L71 193Q42 177 41 146V110Q28 97 36 81Q27 61 43 51Q41 31 60 28Q68 12 87 18Q96 5 112 6Z', paper: ['#f2edd6', '#c8d1af'], rim: '#93895f', ink: '#234b3a', draw: peony }
};
const motes = [[38, 55, 1.0, -6, -8], [175, 30, .72, 6, -8], [184, 101, .8, 8, -4], [29, 122, .66, -7, -1], [190, 153, .64, 8, 3], [56, 183, .56, -4, 5], [150, 199, .55, 4, 5]];

export function renderBadge(rank, miniature = false) {
  if (!Object.hasOwn(plates, rank)) return '';
  const { name, die, paper, draw } = plates[rank];
  const rim = `var(--fs-plate-rim,${plates[rank].rim})`;
  const ink = `var(--fs-plate-ink,${plates[rank].ink})`;
  const inset = (ratio) => `translate(112 110) scale(${ratio}) translate(-112 -110)`;
  const specks = motes.map(([x, y, r, dx, dy], i) => `<g class="fs-print-mote" style="--mote-x:${dx}px;--mote-y:${dy}px;--mote-delay:${i * 58}ms">${glint(x, y, r)}</g>`).join('');
  // The journal uses the same botanical drawings, cropped to their flowers.
  // Give each plate its own paint servers so no miniature can recolor the seal.
  const frame = miniature
    ? `class="fs-journal-plate" data-rank="${rank}" display="none" viewBox="20 0 184 224"`
    : 'class="fs-bookplate" viewBox="0 0 224 224"';
  const print = `<svg ${frame} aria-hidden="true" focusable="false">
      <defs>
        <linearGradient id="fs-foil" x1="0" y1="0" x2="1" y2=".8" gradientUnits="objectBoundingBox"><stop stop-color="#a17b49"/><stop offset=".19" stop-color="#ffedbc"/><stop offset=".41" stop-color="${rim}"/><stop offset=".64" stop-color="#998153"/><stop offset=".82" stop-color="#e9d2a2"/><stop offset="1" stop-color="#a48959"/></linearGradient>
        <linearGradient id="fs-print" x1="0" y1="0" x2=".85" y2="1" gradientUnits="objectBoundingBox"><stop stop-color="var(--fs-plate-paper-light,${paper[0]})"/><stop offset="1" stop-color="var(--fs-plate-paper-dark,${paper[1]})"/></linearGradient>
        <linearGradient id="fs-ivory" x2=".8" y2="1" gradientUnits="objectBoundingBox"><stop stop-color="#fff5cf"/><stop offset="1" stop-color="#d7d6b6"/></linearGradient>
        <pattern id="fs-engrave" width="5" height="5" patternUnits="userSpaceOnUse"><path d="M-1 1l2-2M0 5l5-5m-1 6 2-2" stroke="#f9edc9" stroke-width=".4" opacity=".14"/></pattern>
        <clipPath id="fs-print-cut"><path d="${die}" transform="${inset(.92)}"/></clipPath>
      </defs>
      <g class="fs-plate-metal"><path d="${die}" fill="#66705a" transform="translate(0 3.5)"/><path d="${die}" fill="url(#fs-foil)" stroke="#8e7950" stroke-width=".7"/>
        <path d="${die}" transform="${inset(.965)}" fill="url(#fs-print)" stroke="#574c39" stroke-width=".9"/>
        <path d="${die}" transform="${inset(.927)}" fill="url(#fs-engrave)" stroke="${rim}" stroke-width=".9"/>
        <g class="fs-etched" display="none" fill="none" stroke="${rim}" stroke-linecap="round">
          <path d="${die}" transform="${inset(.887)}" stroke-width="1.6" stroke-dasharray=".35 4.1" opacity=".7"/>
          <path d="M57 100V130Q57 147 73 151M167 100V130Q167 147 151 151" opacity=".52"/>
          <path d="M54 94L57 88L60 94L57 100ZM164 94L167 88L170 94L167 100Z" fill="${rim}" stroke-width=".3"/>
        </g>
        <g class="fs-plate-flower" clip-path="url(#fs-print-cut)">${miniature ? `<g transform="translate(0 26)">${draw()}</g>` : draw()}</g>
        ${miniature ? '' : `
        <g fill="none" stroke="${rim}" stroke-width=".8" opacity=".9"><path d="M65 146Q83 142 101 146M123 146Q141 142 159 146"/><path d="M106 146l6-2 6 2-6 2Z" fill="${rim}"/></g>
        <text x="112" y="173" fill="${ink}" text-anchor="middle" font-family="Georgia,serif" font-size="32" letter-spacing="1">${rank}</text>
        <text x="112" y="189" fill="${ink}" text-anchor="middle" font-family="'Microsoft YaHei',sans-serif" font-size="9.5" letter-spacing="1.7">${name}</text>`}
      </g>
      ${miniature ? '' : `<g class="fs-print-motes" fill="${rim}">${specks}</g>`}
    </svg>`;
  if (!miniature) return print;
  const prefix = 'fs-journal-' + rank + '-';
  return print.replaceAll('id="fs-', 'id="' + prefix).replaceAll('url(#fs-', 'url(#' + prefix);
}

export function badgeNameFor(rank) {
  return Object.hasOwn(plates, rank) ? plates[rank].name : '';
}
