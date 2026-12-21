import type { Language } from "@/lib/i18n";

const pt = {
  filters: "Amigos, pedidos e bloqueios",
  manage: "O perfil completo é o padrão. Em Compartilhar, escolha o que cada amigo vê.",
  viewRequests: "Ver pedidos recebidos",
  viewFriends: "Voltar aos amigos",
  received: "Pedidos recebidos",
  sent: "Pedidos enviados",
  blocked: "Contas bloqueadas",
  noBlocked: "As contas que você bloquear vão aparecer aqui.",
  noSent: "Os pedidos que aguardam resposta aparecem aqui.",
  noReceived:
    "Quando alguém enviar um pedido, você poderá aceitar ou recusar aqui.",
  sentNotice: "Pedido de amizade enviado.",
  connected: "Amizade confirmada.",
  declined: "Pedido recusado.",
  canceled: "Pedido cancelado.",
  unblocked: "Conta desbloqueada.",
  duplicate: "Confira suas amizades e os pedidos que já enviou.",
  retryLater: "Você enviou muitos convites. Tente novamente em alguns minutos.",
};

export const listCopy: Record<Language, typeof pt> = {
  "pt-BR": pt,
  en: {
    filters: "Friends, requests and blocked accounts",
    manage: "Full profiles are shared by default. Use Share to choose what each friend sees.",
    viewRequests: "View requests",
    viewFriends: "Back to friends",
    received: "Received requests",
    sent: "Sent requests",
    blocked: "Blocked accounts",
    noBlocked: "Accounts you block will appear here.",
    noSent: "Requests awaiting a reply appear here.",
    noReceived:
      "When someone sends a request, you can accept or decline it here.",
    sentNotice: "Friend request sent.",
    connected: "Friendship confirmed.",
    declined: "Request declined.",
    canceled: "Request canceled.",
    unblocked: "Account unblocked.",
    duplicate: "Check your friends and the requests you’ve already sent.",
    retryLater: "You’ve sent too many invites. Try again in a few minutes.",
  },
  es: {
    filters: "Amigos, solicitudes y bloqueos",
    manage: "Por defecto se comparten los perfiles completos. En Compartir, elige qué ve cada amigo.",
    viewRequests: "Ver solicitudes recibidas",
    viewFriends: "Volver a amigos",
    received: "Solicitudes recibidas",
    sent: "Solicitudes enviadas",
    blocked: "Cuentas bloqueadas",
    noBlocked: "Las cuentas que bloquees aparecerán aquí.",
    noSent: "Aquí aparecen las solicitudes que esperan respuesta.",
    noReceived:
      "Cuando alguien te envíe una solicitud, podrás aceptarla o rechazarla aquí.",
    sentNotice: "Solicitud de amistad enviada.",
    connected: "Amistad confirmada.",
    declined: "Solicitud rechazada.",
    canceled: "Solicitud cancelada.",
    unblocked: "Cuenta desbloqueada.",
    duplicate: "Revisa tus amistades y las solicitudes que ya enviaste.",
    retryLater:
      "Has enviado demasiadas invitaciones. Inténtalo de nuevo en unos minutos.",
  },
};
