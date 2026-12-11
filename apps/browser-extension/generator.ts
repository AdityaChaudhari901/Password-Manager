const alphabets = {
  lowercase: 'abcdefghijklmnopqrstuvwxyz',
  uppercase: 'ABCDEFGHIJKLMNOPQRSTUVWXYZ',
  digits: '0123456789',
  symbols: '!@#$%^&*()-_=+[]{}:,.?',
};

export type CharacterGroup = keyof typeof alphabets;
export const generatorGroups: readonly CharacterGroup[] = [
  'lowercase',
  'uppercase',
  'digits',
  'symbols',
];
export const generatorLimits = { min: 12, max: 128, default: 20 } as const;

export interface GeneratorOptions {
  length: number;
  groups: readonly CharacterGroup[];
  excludeAmbiguous: boolean;
}

function uniformIndex(size: number, draw: () => number): number {
  const range = 2 ** 32;
  const limit = range - (range % size);
  for (let attempt = 0; attempt < 32; attempt += 1) {
    const word = draw();
    if (Number.isInteger(word) && word >= 0 && word < limit) {
      return word % size;
    }
  }
  throw new Error(
    'Password generation could not get enough random data. Try again.',
  );
}

export function generatePassword(
  options: GeneratorOptions,
  randomWord?: () => number,
): string {
  const { length, excludeAmbiguous } = options;
  if (
    !Number.isInteger(length) ||
    length < generatorLimits.min ||
    length > generatorLimits.max
  ) {
    throw new RangeError('Choose a whole-number length from 12 to 128.');
  }
  const selected = [...new Set(options.groups)];
  if (
    !selected.length ||
    selected.some((group) => !Object.hasOwn(alphabets, group))
  ) {
    throw new RangeError('Choose at least one supported character group.');
  }
  const groups = selected.map((group) =>
    excludeAmbiguous
      ? alphabets[group].replace(/[Il1O0o]/g, '')
      : alphabets[group],
  );
  const alphabet = groups.join('');
  const buffer = new Uint32Array(1);
  const draw =
    randomWord ??
    (() => {
      const [word] = crypto.getRandomValues(buffer);
      if (word === undefined)
        throw new Error('Password generation could not read random data.');
      return word;
    });

  // Reject whole candidates so required groups do not occupy fixed positions.
  for (let attempt = 0; attempt < 256; attempt += 1) {
    const characters = Array.from({ length }, () =>
      alphabet.charAt(uniformIndex(alphabet.length, draw)),
    );
    if (
      groups.every((group) =>
        characters.some((character) => group.includes(character)),
      )
    ) {
      return characters.join('');
    }
  }
  throw new Error(
    'Password generation did not find a matching value. Try again.',
  );
}
