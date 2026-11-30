// Как называть «это устройство» в подписях: на телефоне — «Этот телефон»,
// не «Этот ПК». Тип берётся из app_bootstrap.desktop (cfg!(desktop) в Tauri):
// работает и без входа, и без сети. Хук — useHere (ipc/queries).
export interface Here {
  phone: boolean;
  /** «Этот ПК» — подпись полосы «Где лежит» */
  name: string;
  /** «на этот ПК» — куда скачать */
  to: string;
  /** «на этом ПК» */
  at: string;
  /** «с этого ПК» */
  from: string;
  /** Коротко для чипов и подписей: «на ПК» / «здесь» («на телефоне» — это о другом телефоне, onDevice). */
  short: string;
  /** Чип главы в списке «Точнее»: «на этом ПК» / «здесь» */
  chip: string;
}

const PC: Here = { phone: false, name: "Этот ПК", to: "на этот ПК", at: "на этом ПК", from: "с этого ПК", short: "на ПК", chip: "на этом ПК" };
const PHONE: Here = { phone: true, name: "Этот телефон", to: "на этот телефон", at: "на этом телефоне", from: "с этого телефона", short: "здесь", chip: "здесь" };

/** desktop === false — телефон; пока bootstrap не пришёл — ПК (как раньше). */
export const hereOf = (desktop: boolean | undefined): Here => (desktop === false ? PHONE : PC);
