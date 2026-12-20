export const FEET = 450;

export const shapes = {
  acorn: {
    top: '<rect x="242" y="78" width="30" height="64" rx="15" transform="rotate(14 257 110)"/><path d="M96 208 A80 80 0 0 1 176 128 H336 A80 80 0 0 1 416 208 V212 Q416 228 400 228 H112 Q96 228 96 212 Z"/>',
    body: "M153.5 248 H358.5 Q382.5 248 382.5 259.7 C396.1 314.2 388.3 376.4 322.2 423.1 C314.4 429 307.1 433.9 300.3 438.3 C276 454 236 454 211.7 438.3 C204.9 433.9 197.6 429 189.8 423.1 C123.7 376.4 115.9 314.2 129.5 259.7 Q129.5 248 153.5 248 Z",
    mark: "",
    eyes: '<rect x="190" y="303" width="38" height="62" rx="19"/><rect x="290" y="303" width="38" height="62" rx="19"/>',
    topFoot: 228,
    eyeMiddle: 334,
  },
  chestnut: {
    top: '<path d="M256 74 C268 90 282 106 300 118 C276 128 236 128 212 118 C230 106 244 90 256 74 Z"/>',
    body: "M256 138 C318 164 410 230 410 330 C410 404 344 450 256 450 C168 450 102 404 102 330 C102 230 194 164 256 138 Z",
    mark: '<path d="M120 392 C170 420 342 420 392 392 C372 432 320 450 256 450 C192 450 140 432 120 392 Z"/>',
    eyes: '<rect x="187" y="287" width="38" height="62" rx="19"/><rect x="287" y="287" width="38" height="62" rx="19"/>',
    topFoot: 124,
    eyeMiddle: 318,
  },
  peanut: {
    top: '<path d="M256 130 C250 100 236 80 210 72 C204 98 222 120 256 130 Z"/><path d="M256 130 C262 96 282 76 316 72 C320 104 292 126 256 130 Z"/>',
    body: "M256 146 C330 146 362 196 362 244 C362 284 342 300 342 320 C342 342 370 360 370 396 C370 432 320 450 256 450 C192 450 142 432 142 396 C142 360 170 342 170 320 C170 300 150 284 150 244 C150 196 182 146 256 146 Z",
    mark: "",
    eyes: '<rect x="195" y="221" width="34" height="54" rx="17"/><rect x="283" y="221" width="34" height="54" rx="17"/>',
    topFoot: 130,
    eyeMiddle: 248,
  },
  pine_cone: {
    top: '<rect x="242" y="62" width="28" height="66" rx="14" transform="rotate(-10 256 95)"/>',
    body: "M256 142 C330 142 392 200 392 290 C392 372 330 438 256 450 C182 438 120 372 120 290 C120 200 182 142 256 142 Z",
    mark: "",
    eyes: '<rect x="187" y="269" width="38" height="62" rx="19"/><rect x="287" y="269" width="38" height="62" rx="19"/>',
    topFoot: 128,
    eyeMiddle: 300,
  },
  seed: {
    top: '<path d="M236 88 C240 68 272 68 276 88 L268 114 H244 Z"/>',
    body: "M256 128 C322 150 372 230 372 316 C372 396 320 450 256 450 C192 450 140 396 140 316 C140 230 190 150 256 128 Z",
    mark: "",
    eyes: '<rect x="191" y="289" width="38" height="62" rx="19"/><rect x="283" y="289" width="38" height="62" rx="19"/>',
    topFoot: 114,
    eyeMiddle: 320,
  },
  bean: {
    top: '<path d="M262 196 C254 160 270 126 306 112 C318 146 304 180 262 196 Z"/><rect x="250" y="176" width="20" height="38" rx="10"/>',
    body: "M104 296 C104 232 160 206 212 222 C240 231 272 231 300 222 C352 206 408 232 408 296 C408 386 340 450 256 450 C172 450 104 386 104 296 Z",
    mark: "",
    eyes: '<rect x="187" y="295" width="38" height="62" rx="19"/><rect x="287" y="295" width="38" height="62" rx="19"/>',
    topFoot: 214,
    eyeMiddle: 326,
  },
} as const;

export const FIRST = {
  kind: "acorn",
  body: "acorn",
  top: "bark",
} as const;
