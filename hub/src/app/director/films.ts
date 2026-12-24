// Only the camera transform and horizontal FOV travel with each frame.
// Unreal world centimetres, then degrees in FlyCam's console order.
export type Pose = [x: number, y: number, z: number, pitch: number, yaw: number, roll: number, fov: number];

export type Mark = {
  frame: number;
  label: string;
  subject: string;
  title: string;
  note: string;
  wide: Pose;
  portrait: Pose;
};

export type Film = {
  id: string;
  label: string;
  navLabel: string;
  title: string;
  guide: string;
  sheet: string;
  frames: number;
  youtube?: { wide: string; short: string };
  inspiration?: { creator: string; profile: string; clip: string };
  openingFrame: number;
  marks: Mark[];
};

export const films: Film[] = [
  {
    id: "part-1",
    label: "Grass Detail / Part 01",
    navLabel: "01 · Magnum",
    title: "Blood Gulch got a little too clear",
    guide: "/docs/guides/director-grass-detail",
    sheet: "grass-detail-1.csv",
    frames: 894,
    youtube: {
      wide: "https://www.youtube.com/watch?v=ogXF4wltZYQ",
      short: "https://www.youtube.com/shorts/xdLozzoRXbU",
    },
    openingFrame: 360,
    marks: [
      {
        frame: 105,
        label: "Setup",
        subject: "The teal spotter turns toward Mac",
        title: "Who’s asking?",
        note: "The wide shot keeps both Spartans in the conversation. The phone camera moves in on the teal spotter. Mac gets the whole frame when he answers.",
        wide: [12885.84, 25308.97, 667.75, 2.46, -114.61, 0, 43.34],
        portrait: [12830.88, 25208.81, 684.91, 0.13, -127.53, 0, 22.12],
      },
      {
        frame: 360,
        label: "Flash",
        subject: "The Magnum flash lights Mac’s blue armor",
        title: "Cut on the flash",
        note: "The Magnum fires exactly 12 seconds in. The wide camera looks along Mac’s arms. For the Short we swing around to see his stance and leave room for the muzzle flash.",
        wide: [12778.96, 25124.5, 699.85, -5.19, -55.85, -2.3, 58],
        portrait: [12819.97, 25162.75, 710.85, -7.9, -87.27, -2.3, 38],
      },
      {
        frame: 382,
        label: "Brass",
        subject: "A spent case spins above the pistol",
        title: "Follow the empty case",
        note: "Focus leaves the muzzle for the spinning brass. Both cameras use the same position here. Changing just the field of view keeps the case large against Mac’s blurred armor.",
        wide: [12786.3, 25047.42, 702.02, -11.65, -15.02, -0.41, 40],
        portrait: [12786.3, 25047.42, 702.02, -11.65, -15.02, -0.41, 29],
      },
      {
        frame: 465,
        label: "Flight",
        subject: "The copper bullet passes over the canyon floor",
        title: "Ride beside the bullet",
        note: "The camera moves with the copper prop. The canyon sliding past sells the speed. Pulling the portrait camera a few centimetres farther back keeps both ends in view.",
        wide: [19807.74, 40043.55, 675.68, -1.84, -10.7, 16.29, 43.25],
        portrait: [19805.52, 40044.1, 675.76, -1.86, -13.12, 11.73, 32.22],
      },
      {
        frame: 514,
        label: "Focus",
        subject: "Orange comes into focus beyond the blurred bullet",
        title: "Let the audience guess",
        note: "Slip behind the bullet and pull focus to Orange. The soft copper shape at the bottom points the eye toward the wrong target just before the cut.",
        wide: [24568.67, 50234.34, 181.32, 0.94, 62.66, -0.21, 32.63],
        portrait: [24566.79, 50231.4, 181.61, 0.89, 62.58, -0.15, 24.31],
      },
      {
        frame: 536,
        label: "Snip",
        subject: "The tip of a grass blade falls beside an orange boot",
        title: "One blade of grass",
        note: "Eight frames after contact, the tip is still falling. Keep the boot in the background for scale. A tiny snip does more for the joke here than a second gunshot.",
        wide: [25321.19, 51937.28, 66.53, -4.81, -7.89, 0, 70],
        portrait: [25321.19, 51937.28, 66.53, -4.81, -7.89, 0, 33],
      },
    ],
  },
  {
    id: "part-2",
    label: "Grass Detail / Part 02",
    navLabel: "02 · Warthog",
    title: "A little to the left",
    guide: "/docs/guides/director-warthog",
    sheet: "grass-detail-2.csv",
    frames: 894,
    youtube: {
      wide: "https://www.youtube.com/watch?v=OXJNW1hJDBo",
      short: "https://www.youtube.com/shorts/_ODmaxj7AFY",
    },
    openingFrame: 251,
    marks: [
      {
        frame: 138,
        label: "Hands",
        subject: "The spotter measures a small gap with two open gloves",
        title: "Show the distance",
        note: "The spotter brings both open gloves together, then moves them left as a pair. Keep the gap against the bright chest plate so the tiny request reads even on a phone.",
        wide: [12851.18, 25194.43, 686.71, 1.43, -135.52, -0.33, 36.03],
        portrait: [12851.18, 25194.43, 686.71, 1.43, -135.52, -0.33, 18.56],
      },
      {
        frame: 191,
        label: "Spin",
        subject: "The rear tire spins against the grass",
        title: "Cut from hands to horsepower",
        note: "Match the size of the gloves to a spinning Warthog wheel. We dropped the portrait camera about 44 cm so the tire fills the width and the fender still fits above it.",
        wide: [26046.83, 52318.77, 184.69, -13.12, -0.61, -2.1, 59],
        portrait: [26057.38, 52327.7, 140.8, 4.44, -3.26, -2.1, 42],
      },
      {
        frame: 251,
        label: "Jump",
        subject: "Orange launches the Warthog off a ridge",
        title: "Leave the ridge in frame",
        note: "Six frames into the jump, the Warthog has cleared the rock. Backing up for the vertical shot leaves a strip of daylight under the tires and shows how far there is to fall.",
        wide: [20711.79, 50835.95, 1531.9, -1.22, 130.19, -3.67, 53.14],
        portrait: [20875.38, 50671.97, 1536.9, -1.23, 131.05, -3.7, 38.96],
      },
      {
        frame: 281,
        label: "Orbit",
        subject: "The underside of the airborne Warthog against the sky",
        title: "Take the camera underneath",
        note: "Time slows near the top of the arc. We widen the lens and roll the camera under the chassis. The wheels against the blue sky tell you which way the vehicle is facing.",
        wide: [21075.36, 51955.52, 771.75, 61.89, -55.66, 146.07, 98.81],
        portrait: [21038.89, 52001.25, 665.01, 61.79, -54.9, 146.76, 60.87],
      },
      {
        frame: 311,
        label: "Impact",
        subject: "Dust rises as the front tires hit the ground",
        title: "Land in two beats",
        note: "The front wheels touched down one frame ago. The rear pair still has two frames to go. Two suspension hits and a short camera shake give the landing its weight.",
        wide: [23733.5, 52611.82, 312.46, -0.05, -133.46, 1.72, 49],
        portrait: [23733.5, 52611.82, 312.46, -0.05, -133.46, 1.72, 43],
      },
      {
        frame: 796,
        label: "Release",
        subject: "The clipped blade springs upright under the tire",
        title: "Move exactly one inch",
        note: "Orange backs up 2.54 cm. Focus follows the end of the grass as it springs free of the tread. Hold on the cut edge long enough to hear the little pip.",
        wide: [25312.03, 51883.85, 65.35, -5.62, 46.04, 0.4, 40],
        portrait: [25312.03, 51883.85, 65.35, -5.62, 46.04, 0.4, 32],
      },
    ],
  },
  {
    id: "overlook",
    label: "Overlook / Prop study",
    navLabel: "Overlook",
    title: "Blood Gulch Lager",
    guide: "/docs/guides/director-overlook",
    sheet: "overlook.csv",
    frames: 392,
    youtube: {
      wide: "https://www.youtube.com/watch?v=lqVq5vxoajU",
      short: "https://www.youtube.com/shorts/ZIY5R_ZKxuI",
    },
    inspiration: {
      creator: "@gamingnostaIgia",
      profile: "https://x.com/gamingnostaIgia",
      clip: "https://x.com/gamingnostaIgia/status/2135424533247017284/video/1",
    },
    openingFrame: 51,
    marks: [
      {
        frame: 9,
        label: "Label",
        subject: "Red holds a green MJOLNIR Core can in front of the visor",
        title: "Start on the lettering",
        note: "Both lenses start in the same place. A narrower horizontal field of view keeps the lettering legible in portrait. Leave room above the lid for the glove.",
        wide: [8336.61, 29844.02, 2200.17, -4.44, 176.21, -2.27, 50.58],
        portrait: [8336.61, 29844.02, 2200.17, -4.44, 176.21, -2.27, 26.38],
      },
      {
        frame: 38,
        label: "Tab",
        subject: "A gloved fingertip catches the pull tab on the sealed lid",
        title: "Find the edge of the tab",
        note: "Rise above the rim as the finger arrives. We placed the fingertip first and solved back to the wrist and elbow so the glove stays in contact as the lever moves.",
        wide: [8309.2, 29829.6, 2218.31, -36.38, 118.45, -0.58, 49.74],
        portrait: [8309.2, 29829.6, 2218.31, -36.38, 118.45, -0.58, 25.54],
      },
      {
        frame: 51,
        label: "Pop",
        subject: "Droplets rise above the open can as Red lifts the silver tab",
        title: "Let the snap lead the spray",
        note: "The seal breaks at frame 43. Eight frames later, the tab is still rising while the scored panel folds into the can. The camera keeps circling as the droplets slow down.",
        wide: [8303, 29830.44, 2219.05, -40.36, 100.66, 1.07, 49.7],
        portrait: [8303, 29830.44, 2219.05, -40.36, 100.66, 1.07, 25.5],
      },
      {
        frame: 90,
        label: "Reveal",
        subject: "A Warthog sits on the canyon road beyond two softly focused Spartans",
        title: "Cut from the rim to the road",
        note: "The hiss carries across the only cut. Focus starts on the parked Warthog and moves back to the helmets. The portrait camera starts 53 cm higher to fit the ring above the pair.",
        wide: [8040.49, 29569.35, 2327, -16.7, 37.8, 0, 81],
        portrait: [8080, 29600, 2380, -17.25, 37.8, 0, 46],
      },
      {
        frame: 215,
        label: "Sip",
        subject: "Red tips the can against a gold visor while Blue looks across Blood Gulch",
        title: "Keep the rim on the visor",
        note: "The rim meets the helmet at frame 184. From there the helmet drives the can and the elbow follows. A tiny metal tap sells the contact. The gulp sells the impossible part.",
        wide: [8056.42, 29581.71, 2314.24, -16.7, 37.8, 0, 81],
        portrait: [8106.54, 29620.59, 2358.41, -17.25, 37.8, 0, 46],
      },
      {
        frame: 391,
        label: "Settle",
        subject: "The can drops back beside Red’s raised knee as the two Spartans face the valley",
        title: "Watch the ledge move",
        note: "Compare the weapons at the bottom of Reveal and Settle. The portrait camera travels 98 cm forward and 64 cm down. Its lens stays at 46° as the foreground moves past the frame.",
        wide: [8087.17, 29605.56, 2289.59, -16.7, 37.8, 0, 81],
        portrait: [8157.79, 29660.34, 2315.76, -17.25, 37.8, 0, 46],
      },
    ],
  },
];

export function cameraCommands([x, y, z, pitch, yaw, roll, fov]: Pose) {
  return [
    `mjolnir_camera pos ${x} ${y} ${z}`,
    `mjolnir_camera rot ${pitch} ${yaw} ${roll}`,
    `mjolnir_camera fov ${fov}`,
  ];
}
