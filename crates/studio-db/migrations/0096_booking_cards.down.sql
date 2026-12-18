DELETE FROM role_permissions WHERE permission IN ('booking.book_card', 'booking.book_lab_card');
DROP TABLE booking_card_holds;
DROP TABLE booking_cards;
DROP TYPE booking_card_size;
DROP TYPE booking_card_state;
